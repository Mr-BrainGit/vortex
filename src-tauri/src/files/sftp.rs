use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures_util::{StreamExt, TryStreamExt, stream};
use russh::ChannelMsg;
use russh_sftp::client::error::Error as SftpError;
use russh_sftp::client::fs::{File, Metadata};
use russh_sftp::client::{Config, SftpSession};
use russh_sftp::protocol::{FileAttributes, FileType, OpenFlags, StatusCode};
use tokio::time::timeout;

use super::names::{join, name_of, parent, remote_name, remote_path};
use super::{Crumb, FileEntry, FileKind, FolderListing};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::ssh::Link;

const OPENING: Duration = Duration::from_secs(20);
/// Demandes envoyées sans attendre la réponse des précédentes.
pub(super) const PIPELINE: usize = 16;
const MODE: u32 = 0o7777;

/// Canal SFTP ouvert sur une connexion. Il la garde ouverte tant qu'il existe.
pub struct Sftp {
    sftp: SftpSession,
    link: Arc<Link>,
    broken: AtomicBool,
}

/// Fichier en cours d'écriture sur le serveur.
pub struct Incoming {
    pub file: File,
    target: String,
    /// Nom provisoire. Absent quand le fichier existant est réécrit sur place.
    temporary: Option<String>,
    /// Droits du fichier remplacé.
    mode: Option<u32>,
    replaces: bool,
}

impl Sftp {
    pub async fn open(link: Arc<Link>) -> AppResult<Self> {
        let refused = || {
            AppError::new(ErrorCode::SshProtocol, "Ce serveur n'ouvre pas le transfert de fichiers (SFTP).")
                .action("Le service SFTP y est peut-être désactivé, ou réservé à d'autres comptes.")
        };
        let work = async {
            let mut channel = link
                .open_channel()
                .await
                .map_err(|error| refused().detail(error.detail.unwrap_or_default()))?;
            channel.request_subsystem(true, "sftp").await.map_err(|_| refused())?;
            loop {
                match channel.wait().await {
                    Some(ChannelMsg::Success) => break,
                    Some(ChannelMsg::WindowAdjusted { .. }) => {}
                    _ => return Err(refused()),
                }
            }
            let config = Config {
                max_concurrent_writes: 32,
                // Une ligne lente met du temps à vider ce qui est déjà parti.
                request_timeout_secs: 60,
                ..Config::default()
            };
            SftpSession::new_with_config(channel.into_stream(), config).await.map_err(|error| {
                refused()
                    .action(
                        "Un texte affiché par le démarrage du shell, comme .bashrc, peut aussi gêner SFTP.",
                    )
                    .detail(technical(&error))
            })
        };
        let sftp = timeout(OPENING, work).await.map_err(|_| refused().detail("aucune réponse"))??;
        Ok(Self { sftp, link, broken: AtomicBool::new(false) })
    }

    pub fn is_open(&self) -> bool {
        self.link.is_open() && !self.broken.load(Ordering::Relaxed)
    }

    /// Même serveur, même s'il est joint par deux connexions différentes.
    pub fn same_server(&self, other: &Self) -> bool {
        self.link.info.fingerprint == other.link.info.fingerprint
    }

    fn error(&self, error: &SftpError, path: &str) -> AppError {
        let error = explain(error, name_of(path));
        if error.code == ErrorCode::SshInterrupted {
            self.broken.store(true, Ordering::Relaxed);
        }
        error
    }

    pub(super) fn io_error(&self, error: &io::Error, path: &str) -> AppError {
        match error.get_ref().and_then(|inner| inner.downcast_ref::<SftpError>()) {
            Some(inner) => self.error(inner, path),
            None => interrupted().detail(error.kind().to_string()),
        }
    }

    /// Sans chemin, le dossier personnel du compte.
    pub async fn list(&self, path: Option<&str>) -> AppResult<FolderListing> {
        let asked = path.map(remote_path).transpose()?.unwrap_or(".");
        // Ensemble : chaque attente du serveur se voit quand il est loin.
        let (path, entries) = tokio::join!(self.sftp.canonicalize(asked), self.entries(asked));
        let path = path.map_err(|error| self.error(&error, asked))?;
        let entries = entries?;
        let entries = stream::iter(entries)
            .map(|entry| self.resolved(&path, entry))
            .buffered(PIPELINE)
            .collect::<Vec<_>>()
            .await;
        Ok(FolderListing { crumbs: crumbs(&path), separator: "/".into(), path, entries })
    }

    /// Contenu d'un dossier. Les liens ne sont pas suivis.
    pub(super) async fn entries(&self, path: &str) -> AppResult<Vec<FileEntry>> {
        let folder = self.sftp.read_dir(path).await.map_err(|error| self.error(&error, path))?;
        Ok(folder
            .filter_map(|item| {
                let name = item.file_name();
                let unsafe_name = name.is_empty() || name.contains(['/', '\0']);
                (!unsafe_name).then(|| entry(name, &item.metadata()))
            })
            .collect())
    }

    async fn resolved(&self, folder: &str, mut entry: FileEntry) -> FileEntry {
        if entry.link {
            match self.sftp.metadata(join(folder, &entry.name)).await {
                Ok(target) => {
                    let target = self::entry(String::new(), &target);
                    entry = FileEntry { kind: target.kind, size: target.size, ..entry };
                }
                Err(_) => entry.kind = FileKind::BrokenLink,
            }
        }
        entry
    }

    /// `None` si rien ne porte ce nom. Un lien n'est pas suivi.
    pub(super) async fn look(&self, path: &str) -> AppResult<Option<FileEntry>> {
        Ok(self.metadata(path).await?.map(|found| entry(name_of(path).to_owned(), &found)))
    }

    async fn metadata(&self, path: &str) -> AppResult<Option<Metadata>> {
        match self.sftp.symlink_metadata(path).await {
            Ok(found) => Ok(Some(found)),
            Err(SftpError::Status(status)) if status.status_code == StatusCode::NoSuchFile => Ok(None),
            Err(error) => Err(self.error(&error, path)),
        }
    }

    /// Comme `look`, mais un lien donne sa cible.
    pub(super) async fn follow(&self, path: &str) -> AppResult<FileEntry> {
        let found = self.sftp.metadata(path).await.map_err(|error| self.error(&error, path))?;
        Ok(entry(name_of(path).to_owned(), &found))
    }

    pub(super) async fn real_path(&self, path: &str) -> AppResult<String> {
        self.sftp.canonicalize(path).await.map_err(|error| self.error(&error, path))
    }

    pub async fn create_folder(&self, path: &str) -> AppResult<()> {
        remote_name(name_of(remote_path(path)?))?;
        self.free(path).await?;
        self.sftp.create_dir(path).await.map_err(|error| self.error(&error, path))
    }

    pub async fn create_file(&self, path: &str) -> AppResult<()> {
        remote_name(name_of(remote_path(path)?))?;
        self.free(path).await?;
        let flags = OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE;
        let file = self.sftp.open_with_flags(path, flags).await.map_err(|error| self.error(&error, path))?;
        file.close().await.map_err(|error| self.io_error(&error, path))
    }

    /// Renomme ou déplace. Rien n'est jamais remplacé.
    pub async fn rename(&self, from: &str, to: &str) -> AppResult<()> {
        remote_name(name_of(remote_path(to)?))?;
        if remote_path(from)? == to {
            return Ok(());
        }
        if to.starts_with(&join(from, "")) {
            return Err(AppError::invalid("Un dossier ne peut pas être déplacé dans lui-même."));
        }
        self.free(to).await?;
        self.sftp.rename(from, to).await.map_err(|error| self.error(&error, from))
    }

    async fn free(&self, path: &str) -> AppResult<()> {
        if self.metadata(path).await?.is_some() { Err(taken(name_of(path))) } else { Ok(()) }
    }

    /// Supprime sans suivre les liens : le contenu de leur cible n'est jamais touché.
    pub async fn delete(&self, path: &str) -> AppResult<()> {
        if parent(remote_path(path)?).is_none() || matches!(name_of(path), "." | "..") {
            return Err(AppError::invalid("Ce dossier ne peut pas être supprimé."));
        }
        let Some(found) = self.look(path).await? else { return Ok(()) };
        if found.link || found.kind != FileKind::Folder {
            return self.sftp.remove_file(path).await.map_err(|error| self.error(&error, path));
        }
        let mut folders = vec![path.to_owned()];
        let mut next = 0;
        while let Some(folder) = folders.get(next).cloned() {
            next += 1;
            let mut files = Vec::new();
            for entry in self.entries(&folder).await? {
                let path = join(&folder, remote_name(&entry.name)?);
                if entry.kind == FileKind::Folder && !entry.link {
                    folders.push(path)
                } else {
                    files.push(path)
                }
            }
            stream::iter(files.into_iter().map(Ok))
                .try_for_each_concurrent(PIPELINE, |path| async move {
                    self.sftp.remove_file(path.as_str()).await.map_err(|error| self.error(&error, &path))
                })
                .await?;
        }
        // Un dossier est toujours noté après celui qui le contient.
        for folder in folders.iter().rev() {
            self.sftp.remove_dir(folder.as_str()).await.map_err(|error| self.error(&error, folder))?;
        }
        Ok(())
    }

    pub async fn set_mode(&self, path: &str, mode: u32) -> AppResult<()> {
        if mode > MODE {
            return Err(AppError::invalid("Ces droits ne sont pas valables."));
        }
        let change = FileAttributes { permissions: Some(mode), ..FileAttributes::empty() };
        self.sftp.set_metadata(remote_path(path)?, change).await.map_err(|error| self.error(&error, path))
    }

    pub(super) async fn read(&self, path: &str) -> AppResult<File> {
        self.sftp.open(path).await.map_err(|error| self.error(&error, path))
    }

    /// Ouvre un fichier à écrire. Un fichier incomplet ne prend jamais le nom définitif, sauf quand
    /// l'existant est un lien, appartient à un autre compte ou se trouve dans un dossier protégé :
    /// il est alors réécrit sur place, pour garder son propriétaire. `in_place` l'interdit au besoin.
    pub(super) async fn begin(
        &self,
        target: &str,
        mode: Option<u32>,
        replace: bool,
        in_place: bool,
    ) -> AppResult<Incoming> {
        remote_name(name_of(remote_path(target)?))?;
        let existing = self.metadata(target).await?;
        if let Some(existing) = &existing {
            if existing.is_dir() {
                return Err(AppError::new(
                    ErrorCode::FileConflict,
                    format!("Un dossier s'appelle déjà « {} ».", name_of(target)),
                ));
            }
            if !replace {
                return Err(taken(name_of(target)));
            }
        }
        let folder = parent(target).unwrap_or("/");
        let temporary = join(folder, &format!(".{}.vortex", uuid::Uuid::now_v7().simple()));
        // Pendant l'écriture, personne d'autre ne lit un fichier dont les droits seront rétablis à la fin.
        let creation = if existing.is_some() { Some(0o600) } else { mode.map(|mode| mode & 0o777) };
        let attributes = FileAttributes { permissions: creation, ..FileAttributes::empty() };
        let mut denied = None;
        if existing.as_ref().is_none_or(|existing| !existing.is_symlink()) {
            let flags = OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE;
            match self.sftp.open_with_flags_and_attributes(temporary.as_str(), flags, attributes).await {
                Ok(file) => {
                    let same_owner = match &existing {
                        Some(old) => {
                            file.metadata().await.is_ok_and(|new| (new.uid, new.gid) == (old.uid, old.gid))
                        }
                        None => true,
                    };
                    if same_owner {
                        return Ok(Incoming {
                            file,
                            target: target.to_owned(),
                            temporary: Some(temporary),
                            mode: existing.as_ref().and_then(|old| old.permissions).map(|mode| mode & MODE),
                            replaces: existing.is_some(),
                        });
                    }
                    let _ = file.close().await;
                    let _ = self.sftp.remove_file(temporary.as_str()).await;
                }
                Err(error) => denied = Some(self.error(&error, target)),
            }
        }
        match (existing, denied) {
            (None, Some(error)) => return Err(error),
            (_, Some(error)) if error.code == ErrorCode::SshInterrupted => return Err(error),
            _ if !in_place => {
                return Err(AppError::new(
                    ErrorCode::FileFailed,
                    format!("« {} » ne peut pas être remplacé sans risque.", name_of(target)),
                )
                .action("Copiez-le sous un autre nom."));
            }
            _ => {}
        }
        if self.follow(target).await?.kind != FileKind::File {
            return Err(AppError::invalid(format!("« {} » n'est pas un fichier.", name_of(target))));
        }
        let flags = OpenFlags::WRITE | OpenFlags::TRUNCATE;
        let file =
            self.sftp.open_with_flags(target, flags).await.map_err(|error| self.error(&error, target))?;
        Ok(Incoming { file, target: target.to_owned(), temporary: None, mode: None, replaces: true })
    }

    /// Termine l'écriture. Le fichier prend son nom seulement une fois complet.
    pub(super) async fn commit(&self, incoming: Incoming, modified: Option<i64>) -> AppResult<()> {
        let Incoming { file, target, temporary, mode, replaces } = incoming;
        let result = async {
            file.close().await.map_err(|error| self.io_error(&error, &target))?;
            let written = temporary.as_deref().unwrap_or(&target);
            if let Some(mode) = mode {
                let rights = FileAttributes { permissions: Some(mode), ..FileAttributes::empty() };
                self.sftp.set_metadata(written, rights).await.map_err(|error| self.error(&error, &target))?;
            }
            if let Some(time) = modified.and_then(|time| u32::try_from(time).ok()) {
                let dates =
                    FileAttributes { atime: Some(time), mtime: Some(time), ..FileAttributes::empty() };
                // La date est un confort : le contenu, lui, est arrivé.
                let _ = self.sftp.set_metadata(written, dates).await;
            }
            let Some(temporary) = &temporary else { return Ok(()) };
            if replaces {
                let replaced = self.sftp.posix_rename(temporary.as_str(), target.as_str()).await;
                if replaced.map_err(|error| self.error(&error, &target))? {
                    return Ok(());
                }
                // Serveur sans remplacement en une étape : le nouveau contenu est déjà complet.
                self.sftp.remove_file(target.as_str()).await.map_err(|error| self.error(&error, &target))?;
            }
            self.sftp
                .rename(temporary.as_str(), target.as_str())
                .await
                .map_err(|error| self.error(&error, &target))
        }
        .await;
        if result.is_err()
            && let Some(temporary) = &temporary
        {
            let _ = self.sftp.remove_file(temporary.as_str()).await;
        }
        result
    }

    /// Abandonne l'écriture et retire le fichier incomplet.
    pub(super) async fn discard(&self, incoming: Incoming) {
        let Incoming { file, temporary, .. } = incoming;
        let _ = file.close().await;
        if let Some(temporary) = temporary {
            let _ = self.sftp.remove_file(temporary).await;
        }
    }
}

fn entry(name: String, attributes: &Metadata) -> FileEntry {
    let link = attributes.is_symlink();
    let kind = match attributes.file_type() {
        FileType::Dir => FileKind::Folder,
        FileType::Symlink => FileKind::BrokenLink,
        FileType::Other if attributes.permissions.is_some() => FileKind::Other,
        // Un serveur qui ne dit rien de la nature d'un fichier parle d'un fichier ordinaire.
        FileType::File | FileType::Other => FileKind::File,
    };
    FileEntry {
        hidden: name.starts_with('.'),
        name,
        kind,
        link,
        size: attributes.size.unwrap_or(0),
        modified: attributes.mtime.map(i64::from),
        mode: attributes.permissions.map(|mode| mode & MODE),
    }
}

pub(super) fn crumbs(path: &str) -> Vec<Crumb> {
    let mut crumbs = vec![Crumb { name: "/".into(), path: "/".into() }];
    let mut current = String::new();
    for name in path.split('/').filter(|name| !name.is_empty()) {
        current = format!("{current}/{name}");
        crumbs.push(Crumb { name: name.to_owned(), path: current.clone() });
    }
    crumbs
}

pub(super) fn taken(name: &str) -> AppError {
    AppError::new(ErrorCode::FileConflict, format!("« {name} » existe déjà."))
        .action("Choisissez un autre nom.")
}

pub(super) fn interrupted() -> AppError {
    AppError::new(ErrorCode::SshInterrupted, "Le serveur ne répond plus au transfert de fichiers.")
        .action("Vérifiez votre réseau, puis réessayez.")
}

/// Le texte libre du serveur n'est pas repris : il peut citer un chemin ou un compte.
fn explain(error: &SftpError, name: &str) -> AppError {
    let SftpError::Status(status) = error else { return interrupted().detail(technical(error)) };
    match status.status_code {
        StatusCode::NoSuchFile => {
            AppError::new(ErrorCode::NotFound, format!("« {name} » n'existe plus sur le serveur."))
                .action("Actualisez le dossier.")
        }
        StatusCode::PermissionDenied => {
            AppError::new(ErrorCode::FileDenied, format!("Droits insuffisants pour « {name} »."))
                .action("Le compte connecté n'a pas accès à cet élément.")
        }
        StatusCode::NoConnection | StatusCode::ConnectionLost => interrupted(),
        StatusCode::OpUnsupported => {
            AppError::new(ErrorCode::FileFailed, "Ce serveur ne permet pas cette opération.")
        }
        _ => AppError::new(ErrorCode::FileFailed, format!("Le serveur a refusé l'opération sur « {name} »."))
            .action("Vérifiez l'espace disque, les droits et que rien d'autre n'utilise ce fichier."),
    }
    .detail(technical(error))
}

fn technical(error: &SftpError) -> String {
    match error {
        SftpError::Status(status) => format!("SFTP {}", status.status_code),
        SftpError::Timeout => "SFTP, délai dépassé".into(),
        SftpError::Limited(_) => "SFTP, limite du serveur".into(),
        SftpError::IO(_) => "SFTP, canal coupé".into(),
        _ => "SFTP, réponse inattendue".into(),
    }
}
