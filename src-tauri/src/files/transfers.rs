//! File des transferts : envoi, téléchargement et copie d'un serveur à l'autre.
//! Un transfert copie un ou plusieurs éléments, dossiers compris, vers un même dossier.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use futures_util::{StreamExt, TryStreamExt, stream};
use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{Semaphore, watch};
use ts_rs::TS;

use unicode_normalization::UnicodeNormalization;

use super::local::{self, Local, failure, file_name};
use super::names::{join, local_name, name_of, numbered, parent, remote_name, remote_path};
use super::remote::{self, Reader, Remote};
use super::sftp::{PIPELINE, taken};
use super::{Conflict, FileEntry, FileKind};
use crate::error::{AppError, AppResult, ErrorCode};

/// Transferts menés en même temps. Les suivants attendent leur tour.
const RUNNING: usize = 3;
/// Fichiers copiés en même temps dans un transfert.
const FILES: usize = 4;
const CHUNK: usize = 256 * 1024;
const EVERY: Duration = Duration::from_millis(150);
/// Protège d'une arborescence sans fin annoncée par un serveur.
const MAX_ITEMS: usize = 500_000;
const MAX_DEPTH: usize = 100;
const LISTED_FAILURES: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum TransferStatus {
    Waiting,
    /// Parcourt les dossiers pour connaître le total.
    Counting,
    Running,
    Done,
    /// Au moins un élément n'est pas arrivé.
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TransferState {
    pub id: String,
    pub status: TransferStatus,
    /// Premier élément demandé.
    pub name: String,
    pub items: u32,
    pub files_done: u32,
    pub files_total: u32,
    #[ts(type = "number")]
    pub bytes_done: u64,
    #[ts(type = "number")]
    pub bytes_total: u64,
    /// Fichiers laissés de côté : déjà présents, ou qui ne sont pas des fichiers ordinaires.
    pub skipped: u32,
    pub failed: u32,
    /// Noms des premiers éléments en échec.
    pub failures: Vec<String>,
    pub error: Option<AppError>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct Existing {
    pub name: String,
    pub folder: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum TransferStart {
    Started {
        state: TransferState,
    },
    /// Rien n'a commencé : ces noms sont déjà pris à l'arrivée.
    Conflicts {
        existing: Vec<Existing>,
    },
}

/// Une machine, et ce qu'il faut pour lui parler.
#[derive(Clone)]
pub enum Side {
    Local(Arc<Local>),
    Remote(Arc<Remote>),
}

enum Incoming {
    Local(local::Incoming),
    Remote(remote::Incoming),
}

impl Side {
    fn check(&self, path: &str) -> AppResult<()> {
        match self {
            Self::Local(local) => local.allowed(path).map(drop),
            Self::Remote(_) => remote_path(path).map(drop),
        }
    }

    /// Nom donné à la copie. macOS décompose les accents (« e » puis « ´ ») dans les chemins qu'il
    /// fournit : sur un serveur Linux, `cat été.txt` ne trouverait pas un tel fichier.
    fn name(&self, path: &str) -> AppResult<String> {
        match self {
            Self::Local(_) => file_name(Path::new(path)).map(|name| name.nfc().collect()),
            Self::Remote(_) => Ok(name_of(path).to_owned()),
        }
    }

    /// `name` a pu être choisi par un serveur : il est vérifié pour la machine d'arrivée.
    fn child(&self, folder: &str, name: &str) -> AppResult<String> {
        match self {
            Self::Local(_) => Path::new(folder)
                .join(local_name(name)?)
                .into_os_string()
                .into_string()
                .map_err(|_| AppError::invalid("Ce chemin n'est pas lisible.")),
            Self::Remote(_) => Ok(join(folder, remote_name(name)?)),
        }
    }

    async fn look(&self, path: &str) -> AppResult<Option<FileEntry>> {
        match self {
            Self::Local(_) => Local::look(Path::new(path)).await,
            Self::Remote(remote) => remote.look(path).await,
        }
    }

    async fn follow(&self, path: &str) -> AppResult<FileEntry> {
        match self {
            // `look` décrit déjà la cible d'un lien local.
            Self::Local(_) => Local::look(Path::new(path))
                .await?
                .ok_or_else(|| failure(&std::io::ErrorKind::NotFound.into(), Path::new(path))),
            Self::Remote(remote) => remote.follow(path).await,
        }
    }

    async fn entries(&self, path: &str) -> AppResult<Vec<FileEntry>> {
        match self {
            Self::Local(local) => {
                let (local, path) = (local.clone(), path.to_owned());
                tokio::task::spawn_blocking(move || local.list(&path))
                    .await
                    .map_err(|_| {
                        AppError::new(ErrorCode::Internal, "La lecture du dossier a été interrompue.")
                    })?
                    .map(|listing| listing.entries)
            }
            Self::Remote(remote) => remote.entries(path).await,
        }
    }

    async fn create_folder(&self, path: &str) -> AppResult<()> {
        if let Some(existing) = self.look(path).await? {
            let folder = existing.kind == FileKind::Folder
                || (existing.link
                    && self.follow(path).await.is_ok_and(|target| target.kind == FileKind::Folder));
            return if folder { Ok(()) } else { Err(taken(&existing.name)) };
        }
        match self {
            Self::Local(_) => {
                tokio::fs::create_dir(path).await.map_err(|error| failure(&error, Path::new(path)))
            }
            Self::Remote(remote) => remote.create_folder(path).await,
        }
    }

    async fn read(&self, path: &str) -> AppResult<Reader> {
        match self {
            Self::Local(_) => {
                let file = tokio::fs::File::open(path).await;
                Ok(Box::new(file.map_err(|error| failure(&error, Path::new(path)))?))
            }
            Self::Remote(remote) => remote.read(path).await,
        }
    }

    async fn begin(
        &self,
        path: &str,
        mode: Option<u32>,
        replace: bool,
        in_place: bool,
    ) -> AppResult<Incoming> {
        match self {
            Self::Local(_) => Local::begin(Path::new(path), mode, replace).await.map(Incoming::Local),
            Self::Remote(remote) => remote.begin(path, mode, replace, in_place).await.map(Incoming::Remote),
        }
    }

    async fn commit(&self, incoming: Incoming, modified: Option<i64>) -> AppResult<()> {
        match (self, incoming) {
            (_, Incoming::Local(incoming)) => Local::commit(incoming, modified).await,
            (Self::Remote(remote), Incoming::Remote(incoming)) => remote.commit(incoming, modified).await,
            (Self::Local(_), Incoming::Remote(_)) => {
                Err(AppError::new(ErrorCode::Internal, "Le transfert a mélangé deux machines."))
            }
        }
    }

    async fn discard(&self, incoming: Incoming) {
        match (self, incoming) {
            (_, Incoming::Local(incoming)) => Local::discard(incoming).await,
            (Self::Remote(remote), Incoming::Remote(incoming)) => remote.discard(incoming).await,
            (Self::Local(_), Incoming::Remote(_)) => {}
        }
    }

    fn io_error(&self, error: &std::io::Error, path: &str) -> AppError {
        match self {
            Self::Local(_) => failure(error, Path::new(path)),
            Self::Remote(remote) => remote.io_error(error, path),
        }
    }

    fn same_machine(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Local(_), Self::Local(_)) => true,
            (Self::Remote(one), Self::Remote(other)) => one.same_server(other),
            _ => false,
        }
    }
}

impl Incoming {
    fn writer(&mut self) -> &mut (dyn AsyncWrite + Send + Unpin) {
        match self {
            Self::Local(incoming) => &mut incoming.file,
            Self::Remote(incoming) => incoming.writer(),
        }
    }
}

/// Élément à copier. `relative` part du dossier d'arrivée.
#[derive(Debug, Clone)]
struct Item {
    source: String,
    /// Rang de l'élément demandé dont il fait partie.
    root: usize,
    relative: Vec<String>,
    size: u64,
    mode: Option<u32>,
    modified: Option<i64>,
}

pub struct Order {
    pub source: Side,
    pub paths: Vec<String>,
    pub target: Side,
    pub folder: String,
    /// Sans choix, un nom déjà pris arrête tout avant de commencer.
    pub conflict: Option<Conflict>,
}

struct Job {
    id: String,
    sides: Mutex<(Side, Side)>,
    paths: Vec<String>,
    folder: String,
    conflict: Option<Conflict>,
    /// Noms donnés à l'arrivée, gardés d'un essai à l'autre.
    names: Mutex<Vec<String>>,
    /// Fichiers déjà arrivés : un nouvel essai ne les recopie pas.
    arrived: Mutex<HashSet<String>>,
    cancel: watch::Sender<bool>,
    state: Mutex<TransferState>,
    told: Mutex<Instant>,
}

#[derive(Default)]
struct Counters {
    files: AtomicU32,
    bytes: AtomicU64,
    skipped: AtomicU32,
}

enum Stop {
    Cancelled,
    /// Tout le transfert s'arrête : connexion coupée ou disque plein.
    Fatal(AppError),
}

type Tell = Box<dyn Fn(&TransferState) + Send + Sync>;

pub struct Transfers {
    jobs: Mutex<HashMap<String, Arc<Job>>>,
    slots: Semaphore,
    tell: Tell,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn is_fatal(error: &AppError) -> bool {
    matches!(error.code, ErrorCode::SshInterrupted | ErrorCode::StorageUnavailable)
}

impl Transfers {
    pub fn new(tell: impl Fn(&TransferState) + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self { jobs: Mutex::default(), slots: Semaphore::new(RUNNING), tell: Box::new(tell) })
    }

    /// Vérifie, puis lance en tâche de fond. Doit être appelée dans un contexte Tokio.
    pub async fn start(self: &Arc<Self>, order: Order) -> AppResult<TransferStart> {
        let Order { source, paths, target, folder, conflict } = order;
        if paths.is_empty() {
            return Err(AppError::invalid("Choisissez au moins un fichier ou un dossier."));
        }
        target.check(&folder)?;
        let mut names = Vec::new();
        for path in &paths {
            source.check(path)?;
            let name = source.name(path)?;
            target.child(&folder, &name)?;
            if names.contains(&name) {
                return Err(AppError::invalid(format!("Deux éléments s'appellent « {name} »."))
                    .action("Copiez-les l'un après l'autre."));
            }
            names.push(name);
        }
        if source.same_machine(&target) {
            Self::refuse_itself(&source, &paths, &target, &folder, conflict).await?;
        }
        match conflict {
            None => {
                let existing = Self::existing(&target, &folder, &names).await?;
                if !existing.is_empty() {
                    return Ok(TransferStart::Conflicts { existing });
                }
            }
            Some(Conflict::Rename) => {
                for name in &mut names {
                    *name = Self::free_name(&target, &folder, name).await?;
                }
            }
            Some(Conflict::Replace | Conflict::Skip) => {}
        }
        let id = uuid::Uuid::now_v7().to_string();
        let state = TransferState {
            id: id.clone(),
            status: TransferStatus::Waiting,
            name: source.name(&paths[0])?,
            items: u32::try_from(paths.len()).unwrap_or(u32::MAX),
            files_done: 0,
            files_total: 0,
            bytes_done: 0,
            bytes_total: 0,
            skipped: 0,
            failed: 0,
            failures: Vec::new(),
            error: None,
        };
        let job = Arc::new(Job {
            id: id.clone(),
            sides: Mutex::new((source, target)),
            paths,
            folder,
            conflict,
            names: Mutex::new(names),
            arrived: Mutex::default(),
            cancel: watch::Sender::new(false),
            state: Mutex::new(state.clone()),
            told: Mutex::new(Instant::now()),
        });
        lock(&self.jobs).insert(id, job.clone());
        self.launch(job);
        Ok(TransferStart::Started { state })
    }

    /// Copier un fichier sur lui-même le viderait ; un dossier dans lui-même n'a pas de fin.
    async fn refuse_itself(
        source: &Side,
        paths: &[String],
        target: &Side,
        folder: &str,
        conflict: Option<Conflict>,
    ) -> AppResult<()> {
        let (Side::Remote(source), Side::Remote(target)) = (source, target) else {
            return Err(AppError::invalid("Utilisez le gestionnaire de fichiers de votre système.")
                .detail("copie locale"));
        };
        let folder = target.real_path(folder).await?;
        for path in paths {
            let own_folder = source.real_path(parent(path).unwrap_or("/")).await?;
            if own_folder == folder && conflict != Some(Conflict::Rename) {
                return Err(AppError::invalid(format!("« {} » est déjà dans ce dossier.", name_of(path))));
            }
            let real = join(&own_folder, name_of(path));
            if folder == real || folder.starts_with(&join(&real, "")) {
                return Err(AppError::invalid("Un dossier ne peut pas être copié dans lui-même."));
            }
        }
        Ok(())
    }

    async fn existing(target: &Side, folder: &str, names: &[String]) -> AppResult<Vec<Existing>> {
        let found: Vec<Option<FileEntry>> = stream::iter(names.to_vec())
            .map(|name| async move { target.look(&target.child(folder, &name)?).await })
            .buffered(PIPELINE)
            .try_collect()
            .await?;
        Ok(names
            .iter()
            .zip(found)
            .filter_map(|(name, found)| {
                found.map(|found| Existing { name: name.clone(), folder: found.kind == FileKind::Folder })
            })
            .collect())
    }

    async fn free_name(target: &Side, folder: &str, name: &str) -> AppResult<String> {
        let mut candidate = name.to_owned();
        for number in 2..1000 {
            if target.look(&target.child(folder, &candidate)?).await?.is_none() {
                return Ok(candidate);
            }
            candidate = numbered(name, number);
        }
        Err(taken(name))
    }

    /// Reprend ce qui n'est pas arrivé. Les connexions ont pu être rouvertes entre-temps.
    pub fn retry(self: &Arc<Self>, id: &str, source: Side, target: Side) -> AppResult<()> {
        let job = self.job(id)?;
        {
            let mut state = lock(&job.state);
            if !matches!(state.status, TransferStatus::Failed | TransferStatus::Cancelled) {
                return Err(AppError::invalid("Ce transfert n'est pas arrêté."));
            }
            state.status = TransferStatus::Waiting;
            state.error = None;
            state.failures.clear();
            (state.failed, state.skipped, state.files_done, state.bytes_done) = (0, 0, 0, 0);
        }
        *lock(&job.sides) = (source, target);
        job.cancel.send_replace(false);
        self.tell(&job);
        self.launch(job);
        Ok(())
    }

    fn job(&self, id: &str) -> AppResult<Arc<Job>> {
        lock(&self.jobs).get(id).cloned().ok_or_else(|| AppError::missing("Ce transfert n'existe plus."))
    }

    pub fn cancel(&self, id: &str) -> AppResult<()> {
        self.job(id)?.cancel.send_replace(true);
        Ok(())
    }

    /// Retire de la liste les transferts terminés parmi ceux qui sont donnés.
    pub fn forget(&self, ids: &[String]) {
        lock(&self.jobs).retain(|id, job| !ids.contains(id) || lock(&job.state).is_active());
    }

    pub fn active_count(&self) -> usize {
        lock(&self.jobs).values().filter(|job| lock(&job.state).is_active()).count()
    }

    fn tell(&self, job: &Job) {
        *lock(&job.told) = Instant::now();
        let state = lock(&job.state).clone();
        (self.tell)(&state);
    }

    fn set_status(&self, job: &Job, status: TransferStatus) {
        lock(&job.state).status = status;
        self.tell(job);
    }

    fn launch(self: &Arc<Self>, job: Arc<Job>) {
        let transfers = self.clone();
        tokio::spawn(async move {
            let mut cancelled = job.cancel.subscribe();
            let result = {
                let slot = tokio::select! {
                    slot = transfers.slots.acquire() => slot.ok(),
                    _ = cancelled.wait_for(|cancel| *cancel) => None,
                };
                match slot {
                    Some(_slot) => transfers.run(&job).await,
                    None => Err(Stop::Cancelled),
                }
            };
            {
                let mut state = lock(&job.state);
                state.status = match result {
                    Err(Stop::Cancelled) => TransferStatus::Cancelled,
                    Err(Stop::Fatal(error)) => {
                        state.error = Some(error);
                        TransferStatus::Failed
                    }
                    Ok(()) if state.failed > 0 => TransferStatus::Failed,
                    Ok(()) => TransferStatus::Done,
                };
                tracing::info!(
                    id = job.id,
                    status = ?state.status,
                    files = state.files_done,
                    failed = state.failed,
                    code = ?state.error.as_ref().map(|error| error.code),
                    "transfert terminé"
                );
            }
            transfers.tell(&job);
        });
    }

    async fn run(&self, job: &Job) -> Result<(), Stop> {
        let (source, target) = lock(&job.sides).clone();
        self.set_status(job, TransferStatus::Counting);
        let mut cancelled = job.cancel.subscribe();
        let (folders, files) = tokio::select! {
            plan = self.plan(job, &source) => plan?,
            _ = cancelled.wait_for(|cancel| *cancel) => return Err(Stop::Cancelled),
        };
        {
            let mut state = lock(&job.state);
            state.files_total = u32::try_from(files.len()).unwrap_or(u32::MAX);
            state.bytes_total = files.iter().map(|file| file.size).sum();
        }
        self.set_status(job, TransferStatus::Running);

        for folder in &folders {
            if *job.cancel.borrow() {
                return Err(Stop::Cancelled);
            }
            let made = async { target.create_folder(&job.destination(&target, folder)?).await }.await;
            if let Err(error) = made {
                job.failed(folder, error)?;
            }
        }
        let counters = Counters::default();
        let skipped = lock(&job.state).skipped;
        counters.skipped.store(skipped, Relaxed);
        stream::iter(files.iter().map(Ok))
            .try_for_each_concurrent(FILES, |file| {
                let (source, target, counters) = (&source, &target, &counters);
                async move {
                    if *job.cancel.borrow() {
                        return Err(Stop::Cancelled);
                    }
                    let before = AtomicU64::new(0);
                    match self.copy(job, source, target, file, counters, &before).await {
                        Ok(()) => {
                            counters.files.fetch_add(1, Relaxed);
                        }
                        Err(CopyStop::Skipped) => {
                            counters.skipped.fetch_add(1, Relaxed);
                            counters.bytes.fetch_add(file.size, Relaxed);
                        }
                        Err(CopyStop::Cancelled) => return Err(Stop::Cancelled),
                        Err(CopyStop::Failed(error)) => {
                            // Les octets d'un fichier abandonné ne comptent pas comme arrivés.
                            counters.bytes.fetch_sub(before.load(Relaxed), Relaxed);
                            job.failed(file, error)?;
                        }
                    }
                    self.progress(job, counters, false);
                    Ok(())
                }
            })
            .await
            .inspect_err(|_| self.progress(job, &counters, true))?;
        self.progress(job, &counters, true);
        Ok(())
    }

    fn progress(&self, job: &Job, counters: &Counters, last: bool) {
        {
            let mut state = lock(&job.state);
            state.files_done = counters.files.load(Relaxed);
            state.bytes_done = counters.bytes.load(Relaxed);
            state.skipped = counters.skipped.load(Relaxed);
        }
        if !last && lock(&job.told).elapsed() >= EVERY {
            self.tell(job);
        }
    }

    /// Parcourt ce qui est demandé. Un lien choisi est suivi ; à l'intérieur d'un dossier, un lien vers
    /// un fichier est copié comme un fichier, et un lien vers un dossier est ignoré car il peut boucler.
    async fn plan(&self, job: &Job, source: &Side) -> Result<(Vec<Item>, Vec<Item>), Stop> {
        let (mut folders, mut files) = (Vec::new(), Vec::new());
        let mut skipped = 0;
        for (root, path) in job.paths.iter().enumerate() {
            let entry = match source.follow(path).await {
                Ok(entry) => entry,
                Err(error) => {
                    let item = Item::new(path.clone(), root, Vec::new(), None);
                    job.failed(&item, error)?;
                    continue;
                }
            };
            let item = Item::new(path.clone(), root, Vec::new(), Some(&entry));
            match entry.kind {
                FileKind::File => files.push(item),
                FileKind::Folder => folders.push(item),
                FileKind::BrokenLink | FileKind::Other => skipped += 1,
            }
        }
        let mut next = 0;
        while let Some(folder) = folders.get(next).cloned() {
            next += 1;
            let entries = match source.entries(&folder.source).await {
                Ok(entries) => entries,
                Err(error) => {
                    job.failed(&folder, error)?;
                    continue;
                }
            };
            for mut entry in entries {
                let path = match source.child(&folder.source, &entry.name) {
                    Ok(path) => path,
                    Err(error) => {
                        job.failed(&folder, error)?;
                        continue;
                    }
                };
                let link = entry.link;
                if link && matches!(source, Side::Remote(_)) {
                    match source.follow(&path).await {
                        Ok(target) => entry = target,
                        Err(error) if is_fatal(&error) => return Err(Stop::Fatal(error)),
                        Err(_) => entry.kind = FileKind::BrokenLink,
                    }
                }
                let mut relative = folder.relative.clone();
                relative.push(name_in(source, &path)?);
                let item = Item::new(path, folder.root, relative, Some(&entry));
                match entry.kind {
                    FileKind::File => files.push(item),
                    FileKind::Folder if !link && item.relative.len() < MAX_DEPTH => folders.push(item),
                    _ => skipped += 1,
                }
            }
            if folders.len() + files.len() > MAX_ITEMS {
                return Err(Stop::Fatal(
                    AppError::invalid("Ce dossier contient trop d'éléments pour un seul transfert.")
                        .action("Copiez ses sous-dossiers séparément, ou faites-en une archive."),
                ));
            }
        }
        lock(&job.state).skipped = skipped;
        Ok((folders, files))
    }

    async fn copy(
        &self,
        job: &Job,
        source: &Side,
        target: &Side,
        file: &Item,
        counters: &Counters,
        moved: &AtomicU64,
    ) -> Result<(), CopyStop> {
        if lock(&job.arrived).contains(&file.source) {
            counters.bytes.fetch_add(file.size, Relaxed);
            return Ok(());
        }
        let path = job.destination(target, file)?;
        if job.conflict == Some(Conflict::Skip) && target.look(&path).await?.is_some() {
            return Err(CopyStop::Skipped);
        }
        let _turn = match (source, target) {
            (Side::Remote(source), Side::Remote(target)) => source.turn(target).await,
            _ => None,
        };
        let mut reader = source.read(&file.source).await?;
        let replace = job.conflict == Some(Conflict::Replace);
        // Réécrire sur place un fichier du même serveur pourrait vider la source, par un lien.
        let in_place = !source.same_machine(target);
        let mut incoming = target.begin(&path, file.mode, replace, in_place).await?;
        let mut cancelled = job.cancel.subscribe();
        let pump = async {
            let mut buffer = vec![0; CHUNK];
            let writer = incoming.writer();
            loop {
                let read =
                    reader.read(&mut buffer).await.map_err(|error| source.io_error(&error, &file.source))?;
                if read == 0 {
                    return Ok::<_, AppError>(());
                }
                writer.write_all(&buffer[..read]).await.map_err(|error| target.io_error(&error, &path))?;
                let read = read as u64;
                moved.fetch_add(read, Relaxed);
                counters.bytes.fetch_add(read, Relaxed);
                self.progress(job, counters, false);
            }
        };
        let result = tokio::select! {
            result = pump => result.map_err(CopyStop::Failed),
            _ = cancelled.wait_for(|cancel| *cancel) => Err(CopyStop::Cancelled),
        };
        if let Err(stop) = result {
            target.discard(incoming).await;
            return Err(stop);
        }
        target.commit(incoming, file.modified).await?;
        lock(&job.arrived).insert(file.source.clone());
        Ok(())
    }
}

enum CopyStop {
    /// Déjà présent, et à garder.
    Skipped,
    Cancelled,
    Failed(AppError),
}

impl From<AppError> for CopyStop {
    fn from(error: AppError) -> Self {
        Self::Failed(error)
    }
}

fn name_in(side: &Side, path: &str) -> Result<String, Stop> {
    side.name(path).map_err(Stop::Fatal)
}

impl Item {
    fn new(source: String, root: usize, relative: Vec<String>, entry: Option<&FileEntry>) -> Self {
        Self {
            source,
            root,
            relative,
            size: entry.map_or(0, |entry| entry.size),
            mode: entry.and_then(|entry| entry.mode),
            modified: entry.and_then(|entry| entry.modified),
        }
    }
}

impl Job {
    fn destination(&self, target: &Side, item: &Item) -> AppResult<String> {
        let root = lock(&self.names).get(item.root).cloned().unwrap_or_default();
        let mut path = target.child(&self.folder, &root)?;
        for name in &item.relative {
            path = target.child(&path, name)?;
        }
        Ok(path)
    }

    /// Note un échec et continue, sauf s'il condamne la suite.
    fn failed(&self, item: &Item, error: AppError) -> Result<(), Stop> {
        if is_fatal(&error) {
            return Err(Stop::Fatal(error));
        }
        let mut state = lock(&self.state);
        state.failed += 1;
        if state.failures.len() < LISTED_FAILURES {
            let name = item.relative.last().cloned();
            state.failures.push(name.unwrap_or_else(|| name_of(&item.source).to_owned()));
        }
        state.error.get_or_insert(error);
        Ok(())
    }
}

impl TransferState {
    fn is_active(&self) -> bool {
        matches!(self.status, TransferStatus::Waiting | TransferStatus::Counting | TransferStatus::Running)
    }
}
