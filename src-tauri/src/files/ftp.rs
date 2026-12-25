//! Fichiers d'un serveur FTP, en clair ou protégés par TLS (FTPS). Une connexion FTP ne fait qu'une chose à
//! la fois : la principale sert aux dossiers, et chaque transfert en a une autre.

use std::io;
use std::ops::{Deref, DerefMut};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context as Task, Poll, ready};
use std::time::Duration;

use futures_util::future::BoxFuture;
use rustls::ClientConfig;
use rustls::NamedGroup;
use rustls::client::{ClientSessionStore, Resumption, Tls12ClientSessionValue, Tls13ClientSessionValue};
use rustls::pki_types::ServerName;
use suppaftp::tokio::{AsyncRustlsConnector, AsyncRustlsFtpStream, AsyncRustlsStream, TransferStream};
use suppaftp::types::FileType;
use suppaftp::{FtpError, FtpResult, Mode, Status};
use time::OffsetDateTime;
use time::macros::format_description;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, ReadBuf};
use tokio::sync::{MutexGuard, OwnedSemaphorePermit, Semaphore, SemaphorePermit, watch};
use tokio::time::{Instant, Sleep, timeout};
use tokio_rustls::TlsConnector;

use super::ftp_list::{described, human, machine};
use super::names::{join, name_of, parent, remote_name, remote_path};
use super::remote::Reader;
use super::sftp::{crumbs, interrupted, taken};
use super::{FileEntry, FileKind, FolderListing};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::login::Login;
use crate::network::trust::Guard;
use crate::secret::Secret;
use crate::ssh::dialogue::{Connected, Dialogue, Step, Stop};
use crate::ssh::{Context, dial};
use crate::storage::{Encoding, Hop, Protocol, Route};

type Data = TransferStream<AsyncRustlsStream>;

const COMMAND: Duration = Duration::from_secs(60);
/// Un gros dossier met du temps à être décrit.
const LISTING: Duration = Duration::from_secs(180);
const DATA: Duration = Duration::from_secs(20);
/// Un transfert où plus rien ne passe est abandonné.
const STALLED: Duration = Duration::from_secs(60);
/// Au-delà, le serveur a pu raccrocher sans prévenir : la connexion est vérifiée avant de servir.
const FRESH: Duration = Duration::from_secs(15);
/// Beaucoup de serveurs limitent le nombre de connexions d'un même compte.
const AT_ONCE: usize = 2;
/// Port où TLS commence dès la connexion.
const IMPLICIT: u16 = 990;
const PAUSE: Duration = Duration::from_millis(500);
const MAX_LIST: u64 = 32 << 20;
const MODE: u32 = 0o7777;

/// Une connexion FTP et ses sessions TLS.
struct Client {
    ftp: AsyncRustlsFtpStream,
    memory: Arc<Memory>,
}

impl Deref for Client {
    type Target = AsyncRustlsFtpStream;

    fn deref(&self) -> &Self::Target {
        &self.ftp
    }
}

impl DerefMut for Client {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.ftp
    }
}

/// Ce qu'il faut pour ouvrir une connexion de plus.
struct Access {
    hop: Hop,
    guard: Option<Arc<Guard>>,
    tls: Option<ClientConfig>,
    encoding: Encoding,
    user: String,
    password: Secret,
}

#[derive(Default)]
struct Features {
    machine_lists: bool,
    set_dates: bool,
}

struct Line {
    client: Option<Client>,
    used: Instant,
}

/// Connexion en service. Elle n'est rendue que si l'échange s'est bien fini : sinon, sa suite serait
/// prise pour la réponse à une autre commande.
struct Busy<'a> {
    line: MutexGuard<'a, Line>,
    client: Client,
}

pub struct Ftp {
    access: Access,
    home: String,
    features: Features,
    /// Certains serveurs prennent `-a` pour un nom de dossier.
    show_hidden: AtomicBool,
    main: tokio::sync::Mutex<Line>,
    spare: Mutex<Vec<(Client, Instant)>>,
    downloads: Pool,
    uploads: Pool,
    copies: Semaphore,
    lost: watch::Sender<bool>,
}

/// Lectures et écritures ont chacune leur réserve : une copie sur le même serveur prend l'une puis l'autre.
struct Pool {
    slots: Arc<Semaphore>,
    active: Arc<AtomicUsize>,
}

struct Lease {
    client: Client,
    _slot: Slot,
}

struct Slot {
    _permit: OwnedSemaphorePermit,
    active: Arc<AtomicUsize>,
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.active.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Pool {
    fn new() -> Self {
        Self { slots: Arc::new(Semaphore::new(AT_ONCE)), active: Arc::default() }
    }
}

/// Fichier en cours d'écriture sur le serveur.
pub struct Incoming {
    data: Timed<Data>,
    lease: Lease,
    target: String,
    /// Nom provisoire. Absent quand le fichier existant est réécrit sur place.
    temporary: Option<String>,
    mode: Option<u32>,
    replaces: bool,
}

impl Incoming {
    pub fn writer(&mut self) -> &mut (dyn AsyncWrite + Send + Unpin) {
        &mut self.data
    }
}

/// Se connecte et s'identifie.
pub async fn open(
    context: &Context,
    route: &Route,
    dialogue: &Dialogue,
) -> Result<(Arc<Ftp>, Connected), Stop> {
    let [hop] = &route.hops[..] else {
        return Err(AppError::invalid("FTP ne passe pas par un bastion.")
            .action("Utilisez SFTP à travers un bastion, ou une connexion directe.")
            .into());
    };
    dialogue.step(&hop.name, Step::Connecting);
    let guard = match route.protocol {
        Protocol::Ftps => Some(Guard::new(&context.database, hop)?),
        _ => None,
    };
    let tls = match &guard {
        Some(guard) => Some(guard.config()?),
        None => None,
    };
    let mut access = Access {
        hop: hop.clone(),
        guard,
        tls,
        encoding: route.encoding,
        user: String::new(),
        password: Secret::new(""),
    };
    // Le certificat se vérifie avant de demander quoi que ce soit.
    let mut ready = loop {
        match access.connect().await {
            Ok(client) => break Some(client),
            Err(error) => {
                let accepted = match &access.guard {
                    Some(guard) => guard.ask(&context.database, dialogue, hop).await?,
                    None => false,
                };
                if !accepted {
                    return Err(error.into());
                }
            }
        }
    };
    let address = match &ready {
        Some(client) => peer(client).await,
        None => None,
    };
    let account = if matches!(hop.port, 21 | IMPLICIT) {
        hop.host.clone()
    } else {
        format!("{}:{}", hop.host, hop.port)
    };
    let mut login = Login::new(hop, &account, context, dialogue).await?;
    dialogue.step(&hop.name, Step::Authenticating);
    access.user.clone_from(&login.user);
    let mut refused = false;
    let mut client = loop {
        // Par usage, un compte anonyme donne n'importe quelle adresse.
        access.password = if login.user.eq_ignore_ascii_case("anonymous") && !refused {
            Secret::new("anonymous@")
        } else {
            login.password(refused).await?
        };
        // Une longue saisie a pu lasser le serveur.
        let first = match ready.take() {
            Some(client) => access.identify(client).await,
            None => Err(FtpError::BadResponse),
        };
        let tried = match first {
            Err(error) if !is_refusal(&error) => access.identify(access.connect().await?).await,
            tried => tried,
        };
        match tried {
            Ok(client) => break client,
            Err(error) if is_refusal(&error) => refused = true,
            Err(error) => return Err(access.explain(&error).into()),
        }
    };
    login.remember().await;
    let features = features(&mut client).await;
    let home = match timeout(COMMAND, client.pwd()).await {
        Ok(Ok(home)) if remote_path(&home).is_ok() => home,
        _ => "/".into(),
    };
    let info = Connected {
        address,
        username: access.user.clone(),
        encrypted: access.tls.is_some(),
        ..Connected::default()
    };
    let ftp = Ftp {
        access,
        home,
        features,
        show_hidden: AtomicBool::new(true),
        main: tokio::sync::Mutex::new(Line { client: Some(client), used: Instant::now() }),
        spare: Mutex::default(),
        downloads: Pool::new(),
        uploads: Pool::new(),
        copies: Semaphore::new(1),
        lost: watch::Sender::new(false),
    };
    Ok((Arc::new(ftp), info))
}

async fn peer(client: &Client) -> Option<String> {
    let control = client.get_ref().await;
    control.peer_addr().ok().map(|address| address.ip().to_string())
}

async fn features(client: &mut Client) -> Features {
    let Ok(Ok(found)) = timeout(COMMAND, client.feat()).await else { return Features::default() };
    let has = |name: &str| found.keys().any(|key| key.eq_ignore_ascii_case(name));
    Features { machine_lists: has("MLST") || has("MLSD"), set_dates: has("MFMT") }
}

fn status(error: &FtpError) -> Option<u32> {
    match error {
        FtpError::UnexpectedResponse(response) => Some(response.status.code()),
        _ => None,
    }
}

/// Le serveur refuse le compte, ou une connexion de plus.
fn is_refusal(error: &FtpError) -> bool {
    status(error) == Some(530)
}

/// La connexion ne peut plus servir.
fn is_cut(error: &FtpError) -> bool {
    match error {
        FtpError::UnexpectedResponse(response) => response.status == Status::NotAvailable,
        _ => true,
    }
}

/// Le texte libre du serveur n'est pas repris : il peut citer un chemin ou un compte.
fn technical(error: &FtpError) -> String {
    match error {
        FtpError::UnexpectedResponse(response) => format!("FTP {}", response.status.code()),
        FtpError::ConnectionError(error) => format!("FTP, {}", error.kind()),
        FtpError::SecureError(_) => "FTP, échec de TLS".into(),
        _ => "FTP, réponse inattendue".into(),
    }
}

fn too_slow() -> FtpError {
    FtpError::ConnectionError(io::ErrorKind::TimedOut.into())
}

async fn limited<T>(limit: Duration, work: impl Future<Output = FtpResult<T>>) -> FtpResult<T> {
    timeout(limit, work).await.unwrap_or_else(|_| Err(too_slow()))
}

impl Access {
    async fn connect(&self) -> AppResult<Client> {
        let limit = Duration::from_secs(u64::from(self.hop.timeout_seconds));
        let stream = dial(&self.hop, limit).await?;
        let connect = async {
            // Les données reprennent la session TLS des commandes, ce que beaucoup de serveurs exigent.
            // Chaque connexion a sa mémoire : un serveur refuse souvent la session d'une autre.
            let memory = Arc::new(Memory::default());
            let connector = self.tls.clone().map(|mut config| {
                config.resumption = Resumption::store(memory.clone());
                AsyncRustlsConnector::from(TlsConnector::from(Arc::new(config)))
            });
            let mut client = match connector {
                Some(tls) if self.hop.port == IMPLICIT => {
                    AsyncRustlsFtpStream::connect_secure_implicit_with_stream(stream, tls, &self.hop.host)
                        .await?
                }
                Some(tls) => {
                    AsyncRustlsFtpStream::connect_with_stream(stream)
                        .await?
                        .into_secure(tls, &self.hop.host)
                        .await?
                }
                None => AsyncRustlsFtpStream::connect_with_stream(stream).await?,
            };
            let v6 = client.get_ref().await.peer_addr().is_ok_and(|address| address.is_ipv6());
            client.set_mode(if v6 { Mode::ExtendedPassive } else { Mode::Passive });
            // L'adresse donnée par le serveur est ignorée : elle pourrait viser une autre machine.
            client.set_passive_nat_workaround(true);
            let ftp = client.passive_stream_builder(|address| {
                Box::pin(async move {
                    timeout(DATA, tokio::net::TcpStream::connect(address))
                        .await
                        .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
                        .map_err(FtpError::ConnectionError)
                })
            });
            Ok(Client { ftp, memory })
        };
        limited(limit.max(DATA), connect).await.map_err(|error| self.explain(&error))
    }

    async fn identify(&self, mut client: Client) -> FtpResult<Client> {
        limited(COMMAND, async {
            client.login(self.user.as_str(), self.password.expose()).await?;
            if self.tls.is_some() && self.hop.port == IMPLICIT {
                client.custom_command("PBSZ 0", &[Status::CommandOk]).await?;
                client.custom_command("PROT P", &[Status::CommandOk]).await?;
            }
            match self.encoding {
                // Sans effet sur un serveur qui l'utilise déjà, ou qui ne connaît pas cette option.
                Encoding::Utf8 => drop(client.opts("UTF8", Some("ON")).await),
                encoding => client.set_encoding(Names(encoding)).await,
            }
            client.transfer_type(FileType::Binary).await?;
            Ok(client)
        })
        .await
    }

    fn explain(&self, error: &FtpError) -> AppError {
        let name = &self.hop.name;
        let error_of = |message: String, action: &str| {
            AppError::new(ErrorCode::SshUnreachable, message).action(action).detail(technical(error))
        };
        match (error, status(error)) {
            (FtpError::SecureError(_), _) => error_of(
                format!("La protection TLS de « {name} » n'a pas pu être établie."),
                "Vérifiez que ce serveur accepte FTPS. Le port 990 commence en TLS, les autres après une demande.",
            ),
            (_, Some(500..=504 | 534)) if self.tls.is_some() => error_of(
                format!("« {name} » ne propose pas FTPS."),
                "Rien n'a été envoyé en clair. Demandez à l'administrateur d'activer TLS, ou utilisez SFTP.",
            ),
            (_, Some(421 | 530)) => error_of(
                format!("« {name} » refuse une connexion de plus."),
                "Il limite peut-être le nombre de connexions. Réessayez dans un instant.",
            ),
            _ => error_of(
                format!("« {name} » ne répond pas comme un serveur FTP."),
                "Vérifiez le port et le protocole. SFTP, malgré son nom, est un autre protocole.",
            ),
        }
    }
}

/// Sessions TLS d'une connexion, reprises par ses données. Un ticket TLS 1.3 ne sert qu'une fois, et certains
/// serveurs en donnent trop peu pour une longue suite de fichiers : la connexion est alors remplacée.
#[derive(Debug, Default)]
struct Memory(Mutex<Kept>);

#[derive(Debug, Default)]
struct Kept {
    group: Option<NamedGroup>,
    tls12: Option<Tls12ClientSessionValue>,
    tickets: Vec<Tls13ClientSessionValue>,
    ticketed: bool,
}

const MAX_TICKETS: usize = 32;

impl Memory {
    fn kept(&self) -> std::sync::MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Le serveur donnait des tickets, et il n'en reste plus.
    fn spent(&self) -> bool {
        let kept = self.kept();
        kept.ticketed && kept.tickets.is_empty()
    }
}

impl ClientSessionStore for Memory {
    fn set_kx_hint(&self, _: ServerName<'static>, group: NamedGroup) {
        self.kept().group = Some(group);
    }

    fn kx_hint(&self, _: &ServerName<'_>) -> Option<NamedGroup> {
        self.kept().group
    }

    fn set_tls12_session(&self, _: ServerName<'static>, value: Tls12ClientSessionValue) {
        self.kept().tls12 = Some(value);
    }

    fn tls12_session(&self, _: &ServerName<'_>) -> Option<Tls12ClientSessionValue> {
        self.kept().tls12.clone()
    }

    fn remove_tls12_session(&self, _: &ServerName<'static>) {
        self.kept().tls12 = None;
    }

    fn insert_tls13_ticket(&self, _: ServerName<'static>, value: Tls13ClientSessionValue) {
        let mut kept = self.kept();
        kept.ticketed = true;
        if kept.tickets.len() < MAX_TICKETS {
            kept.tickets.push(value);
        }
    }

    fn take_tls13_ticket(&self, _: &ServerName<'static>) -> Option<Tls13ClientSessionValue> {
        self.kept().tickets.pop()
    }
}

/// Noms écrits dans un ancien jeu de caractères.
#[derive(Debug)]
struct Names(Encoding);

impl suppaftp::Encoding for Names {
    fn decode(&self, bytes: &[u8]) -> String {
        crate::ssh::charset(self.0).decode_without_bom_handling(bytes).0.into_owned()
    }

    fn encode(&self, text: &str) -> io::Result<Vec<u8>> {
        let (bytes, _, unknown) = crate::ssh::charset(self.0).encode(text);
        if unknown { Err(io::ErrorKind::InvalidInput.into()) } else { Ok(bytes.into_owned()) }
    }
}

impl Ftp {
    pub fn is_open(&self) -> bool {
        !*self.lost.borrow()
    }

    /// Attend que le serveur ne soit plus joignable.
    pub async fn lost(&self) {
        let _ = self.lost.subscribe().wait_for(|lost| *lost).await;
    }

    pub fn same_server(&self, other: &Self) -> bool {
        let place = |ftp: &Self| (ftp.access.hop.host.to_lowercase(), ftp.access.hop.port);
        place(self) == place(other)
    }

    async fn line(&self) -> AppResult<Busy<'_>> {
        let mut line = self.main.lock().await;
        let ready = match line.client.take() {
            Some(client) if line.used.elapsed() < FRESH => Some(client),
            Some(client) => alive(client).await,
            None => None,
        };
        let client = match ready {
            Some(client) => client,
            None => {
                let fresh = self.insist().await;
                fresh.inspect_err(|_| {
                    self.lost.send_replace(true);
                })?
            }
        };
        Ok(Busy { line, client })
    }

    async fn reconnect(&self) -> AppResult<Client> {
        let client = self.access.connect().await?;
        self.access.identify(client).await.map_err(|error| self.access.explain(&error))
    }

    /// Le serveur peut mettre un instant à compter la fermeture d'une connexion précédente.
    async fn insist(&self) -> AppResult<Client> {
        for _ in 0..3 {
            if let Ok(client) = self.reconnect().await {
                return Ok(client);
            }
            tokio::time::sleep(PAUSE).await;
        }
        self.reconnect().await
    }

    /// Une copie sur le même serveur occupe deux connexions : une seule à la fois, sinon plusieurs copies
    /// pourraient toutes attendre leur seconde connexion.
    pub(super) async fn turn(&self) -> Option<SemaphorePermit<'_>> {
        self.copies.acquire().await.ok()
    }

    /// Rend la connexion si elle peut resservir, et traduit l'erreur.
    fn settle<T>(&self, busy: Busy<'_>, result: FtpResult<T>, path: &str) -> AppResult<T> {
        let Busy { mut line, client } = busy;
        if !client.memory.spent() && result.as_ref().err().is_none_or(|error| !is_cut(error)) {
            *line = Line { client: Some(client), used: Instant::now() };
        }
        result.map_err(|error| explain(&error, path))
    }

    pub(super) fn io_error(&self, error: &io::Error, path: &str) -> AppError {
        match error.get_ref().and_then(|inner| inner.downcast_ref::<FtpError>()) {
            Some(inner) => explain(inner, path),
            None => interrupted().detail(error.kind().to_string()),
        }
    }

    pub async fn list(&self, path: Option<&str>) -> AppResult<FolderListing> {
        let path = self.real_path(path.unwrap_or(&self.home)).await?;
        let mut entries = self.entries(&path).await?;
        for entry in entries.iter_mut().filter(|entry| entry.link) {
            *entry = self.resolved(&join(&path, &entry.name), entry.clone()).await?;
        }
        Ok(FolderListing { crumbs: crumbs(&path), separator: "/".into(), path, entries })
    }

    pub(super) async fn entries(&self, path: &str) -> AppResult<Vec<FileEntry>> {
        let mut busy = self.line().await?;
        let result = limited(LISTING, self.lines(&mut busy.client, path)).await;
        let lines = self.settle(busy, result, path)?;
        let read = if self.features.machine_lists { machine } else { human };
        Ok(lines.iter().filter_map(|line| read(line)).collect())
    }

    /// Le dossier devient d'abord le dossier courant : dans un argument de `LIST`, un espace ou une
    /// étoile aurait un autre sens.
    async fn lines(&self, client: &mut Client, path: &str) -> FtpResult<Vec<String>> {
        client.cwd(path).await?;
        if self.features.machine_lists {
            return self.lines_of(client, "MLSD").await;
        }
        if self.show_hidden.load(Ordering::Relaxed) {
            match self.lines_of(client, "LIST -a").await {
                Err(error) if !is_cut(&error) => self.show_hidden.store(false, Ordering::Relaxed),
                listed => return listed,
            }
        }
        self.lines_of(client, "LIST").await
    }

    /// Un serveur ne doit pas pouvoir remplir la mémoire.
    async fn lines_of(&self, client: &mut Client, command: &str) -> FtpResult<Vec<String>> {
        let opening = [Status::AboutToSend, Status::AlreadyOpen];
        let (_, mut data) = client.custom_data_command(command, &opening).await?;
        let mut bytes = Vec::new();
        let read = (&mut data).take(MAX_LIST).read_to_end(&mut bytes).await;
        read.map_err(FtpError::ConnectionError)?;
        if bytes.len() as u64 == MAX_LIST {
            return Err(FtpError::BadResponse);
        }
        data.finish().await?;
        let text = match self.access.encoding {
            Encoding::Utf8 => String::from_utf8_lossy(&bytes).into_owned(),
            encoding => suppaftp::Encoding::decode(&Names(encoding), &bytes),
        };
        Ok(text.lines().map(str::to_owned).collect())
    }

    async fn resolved(&self, path: &str, entry: FileEntry) -> AppResult<FileEntry> {
        let mut busy = self.line().await?;
        let target = limited(COMMAND, target(&mut busy.client, path)).await;
        Ok(match self.settle(busy, target, path)? {
            Some((kind, size)) => FileEntry { kind, size, ..entry },
            None => FileEntry { kind: FileKind::BrokenLink, ..entry },
        })
    }

    pub(super) async fn look(&self, path: &str) -> AppResult<Option<FileEntry>> {
        remote_path(path)?;
        let Some(folder) = parent(path) else {
            return Ok(described("type=dir; /", "racine"));
        };
        let name = name_of(path);
        let mut busy = self.line().await?;
        if self.features.machine_lists {
            let result = limited(COMMAND, busy.client.mlst(Some(path))).await;
            return match result {
                Err(error) if status(&error) == Some(550) => self.settle(busy, Ok(None), path),
                result => Ok(described(&self.settle(busy, result, path)?, name)),
            };
        }
        // Rien n'est là : inutile de demander toute la liste du dossier.
        let result = limited(COMMAND, target(&mut busy.client, path)).await;
        let there = self.settle(busy, result, path)?.is_some();
        match self.entries(folder).await {
            Ok(entries) => Ok(entries.into_iter().find(|entry| entry.name == name)),
            Err(error) if !there && error.code != ErrorCode::SshInterrupted => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(super) async fn follow(&self, path: &str) -> AppResult<FileEntry> {
        let entry = self.look(path).await?.ok_or_else(|| {
            AppError::new(ErrorCode::NotFound, format!("« {} » n'existe plus sur le serveur.", name_of(path)))
                .action("Actualisez le dossier.")
        })?;
        if entry.link { self.resolved(path, entry).await } else { Ok(entry) }
    }

    pub(super) async fn real_path(&self, path: &str) -> AppResult<String> {
        remote_path(path)?;
        let mut busy = self.line().await?;
        let result = limited(COMMAND, async {
            busy.client.cwd(path).await?;
            busy.client.pwd().await
        })
        .await;
        let real = self.settle(busy, result, path)?;
        Ok(if remote_path(&real).is_ok() { real } else { path.to_owned() })
    }

    async fn free(&self, path: &str) -> AppResult<()> {
        remote_name(name_of(remote_path(path)?))?;
        if self.look(path).await?.is_some() { Err(taken(name_of(path))) } else { Ok(()) }
    }

    pub async fn create_folder(&self, path: &str) -> AppResult<()> {
        self.free(path).await?;
        let mut busy = self.line().await?;
        let result = limited(COMMAND, busy.client.mkdir(path)).await;
        self.settle(busy, result, path)
    }

    pub async fn create_file(&self, path: &str) -> AppResult<()> {
        self.free(path).await?;
        let mut busy = self.line().await?;
        let result =
            limited(COMMAND, async { busy.client.put_with_stream(path).await?.finish().await }).await;
        self.settle(busy, result, path)
    }

    pub async fn rename(&self, from: &str, to: &str) -> AppResult<()> {
        if remote_path(from)? == to {
            return Ok(());
        }
        if to.starts_with(&join(from, "")) {
            return Err(AppError::invalid("Un dossier ne peut pas être déplacé dans lui-même."));
        }
        self.free(to).await?;
        let mut busy = self.line().await?;
        let result = limited(COMMAND, busy.client.rename(from, to)).await;
        self.settle(busy, result, from)
    }

    /// Chaque élément est d'abord effacé comme un fichier, ce qu'un serveur refuse pour un vrai dossier.
    /// Un lien vers un dossier disparaît donc sans que son contenu soit touché, même mal décrit.
    pub async fn delete(&self, path: &str) -> AppResult<()> {
        if parent(remote_path(path)?).is_none() || matches!(name_of(path), "." | "..") {
            return Err(AppError::invalid("Ce dossier ne peut pas être supprimé."));
        }
        let Some(found) = self.look(path).await? else { return Ok(()) };
        let removed = self.remove(path).await;
        if removed.is_ok() || found.link || found.kind != FileKind::Folder {
            return removed;
        }
        let mut folders = vec![path.to_owned()];
        let mut next = 0;
        while let Some(folder) = folders.get(next).cloned() {
            next += 1;
            for entry in self.entries(&folder).await? {
                let path = join(&folder, remote_name(&entry.name)?);
                match self.remove(&path).await {
                    Ok(()) => {}
                    Err(error) if error.code == ErrorCode::SshInterrupted => return Err(error),
                    Err(_) if entry.kind == FileKind::Folder && !entry.link => folders.push(path),
                    Err(error) => return Err(error),
                }
            }
        }
        // Un dossier est toujours noté après celui qui le contient.
        for folder in folders.iter().rev() {
            let mut busy = self.line().await?;
            let result = limited(COMMAND, busy.client.rmdir(folder)).await;
            self.settle(busy, result, folder)?;
        }
        Ok(())
    }

    async fn remove(&self, path: &str) -> AppResult<()> {
        let mut busy = self.line().await?;
        let result = limited(COMMAND, busy.client.rm(path)).await;
        self.settle(busy, result, path)
    }

    pub async fn set_mode(&self, path: &str, mode: u32) -> AppResult<()> {
        if mode > MODE {
            return Err(AppError::invalid("Ces droits ne sont pas valables."));
        }
        let mut busy = self.line().await?;
        let result = limited(COMMAND, chmod(&mut busy.client, remote_path(path)?, mode)).await;
        self.settle(busy, result, path)
    }

    /// Connexion réservée à un transfert. Si le serveur n'en veut pas d'autre, les transferts se suivent.
    async fn lease(&self, pool: &Pool) -> AppResult<Lease> {
        loop {
            let permit = pool.slots.clone().acquire_owned().await.map_err(|_| interrupted())?;
            let spare = self.spare.lock().unwrap_or_else(PoisonError::into_inner).pop();
            let ready = match spare {
                Some((client, used)) if used.elapsed() < FRESH => Some(client),
                Some((client, _)) => alive(client).await,
                None => None,
            };
            let client = match ready {
                Some(client) => Ok(client),
                None => self.reconnect().await,
            };
            match client {
                Ok(client) => {
                    pool.active.fetch_add(1, Ordering::Relaxed);
                    let _slot = Slot { _permit: permit, active: pool.active.clone() };
                    return Ok(Lease { client, _slot });
                }
                Err(_) if pool.active.load(Ordering::Relaxed) > 0 => permit.forget(),
                Err(_) => {
                    let client = self.insist().await?;
                    pool.active.fetch_add(1, Ordering::Relaxed);
                    let _slot = Slot { _permit: permit, active: pool.active.clone() };
                    return Ok(Lease { client, _slot });
                }
            }
        }
    }

    fn give_back(&self, lease: Lease) {
        if lease.client.memory.spent() {
            return;
        }
        let mut spare = self.spare.lock().unwrap_or_else(PoisonError::into_inner);
        spare.push((lease.client, Instant::now()));
    }

    pub(super) async fn read(self: &Arc<Self>, path: &str) -> AppResult<Reader> {
        remote_path(path)?;
        let mut lease = self.lease(&self.downloads).await?;
        match limited(COMMAND, lease.client.retr_as_stream(path)).await {
            Ok(data) => Ok(Box::new(Download {
                ftp: self.clone(),
                state: Reading::Open(Timed::new(data)),
                lease: Some(lease),
            })),
            Err(error) => {
                if !is_cut(&error) {
                    self.give_back(lease);
                }
                Err(explain(&error, path))
            }
        }
    }

    /// Un fichier incomplet ne prend jamais le nom définitif, sauf quand l'existant est un lien ou se
    /// trouve dans un dossier protégé : il est alors réécrit sur place.
    pub(super) async fn begin(&self, target: &str, replace: bool, in_place: bool) -> AppResult<Incoming> {
        remote_name(name_of(remote_path(target)?))?;
        let existing = self.look(target).await?;
        if let Some(existing) = &existing {
            if existing.kind == FileKind::Folder && !existing.link {
                return Err(AppError::new(
                    ErrorCode::FileConflict,
                    format!("Un dossier s'appelle déjà « {} ».", name_of(target)),
                ));
            }
            if !replace {
                return Err(taken(name_of(target)));
            }
        }
        let mut lease = self.lease(&self.uploads).await?;
        let mut denied = None;
        if existing.as_ref().is_none_or(|existing| !existing.link) {
            let temporary = beside(target);
            match limited(COMMAND, lease.client.put_with_stream(&temporary)).await {
                Ok(data) => {
                    return Ok(Incoming {
                        data: Timed::new(data),
                        lease,
                        target: target.to_owned(),
                        temporary: Some(temporary),
                        mode: existing.as_ref().and_then(|old| old.mode),
                        replaces: existing.is_some(),
                    });
                }
                Err(error) if is_cut(&error) => return Err(explain(&error, target)),
                Err(error) => denied = Some(explain(&error, target)),
            }
        }
        let refusal = match (&existing, denied) {
            (None, Some(error)) => Some(error),
            _ if !in_place => Some(
                AppError::new(
                    ErrorCode::FileFailed,
                    format!("« {} » ne peut pas être remplacé sans risque.", name_of(target)),
                )
                .action("Copiez-le sous un autre nom."),
            ),
            _ if self.follow(target).await?.kind != FileKind::File => {
                Some(AppError::invalid(format!("« {} » n'est pas un fichier.", name_of(target))))
            }
            _ => None,
        };
        if let Some(refusal) = refusal {
            self.give_back(lease);
            return Err(refusal);
        }
        match limited(COMMAND, lease.client.put_with_stream(target)).await {
            Ok(data) => Ok(Incoming {
                data: Timed::new(data),
                lease,
                target: target.to_owned(),
                temporary: None,
                mode: None,
                replaces: true,
            }),
            Err(error) => {
                if !is_cut(&error) {
                    self.give_back(lease);
                }
                Err(explain(&error, target))
            }
        }
    }

    pub(super) async fn commit(&self, incoming: Incoming, modified: Option<i64>) -> AppResult<()> {
        let Incoming { data, mut lease, target, temporary, mode, replaces } = incoming;
        let client = &mut lease.client;
        let result = async {
            // Seule cette réponse dit que tout est arrivé.
            limited(COMMAND, data.inner.finish()).await?;
            let written = temporary.as_deref().unwrap_or(&target);
            if let Some(mode) = mode {
                // Confort : beaucoup de serveurs FTP ne savent pas changer les droits.
                optional(limited(COMMAND, chmod(client, written, mode)).await)?;
            }
            if let Some(date) = modified.filter(|_| self.features.set_dates).and_then(stamp) {
                let command = format!("MFMT {date} {written}");
                optional(limited(COMMAND, client.custom_command(command, &[Status::File])).await)?;
            }
            let Some(temporary) = &temporary else { return Ok(()) };
            limited(COMMAND, settle_name(client, temporary, &target, replaces)).await
        }
        .await;
        let cut = result.as_ref().err().is_some_and(is_cut);
        if !cut {
            self.give_back(lease);
        }
        let Err(error) = result else { return Ok(()) };
        if let Some(temporary) = &temporary {
            let _ = self.remove(temporary).await;
        }
        Err(explain(&error, &target))
    }

    pub(super) async fn discard(&self, incoming: Incoming) {
        let Incoming { data, lease, temporary, .. } = incoming;
        // Fermer la connexion arrête aussi le serveur.
        drop((data, lease));
        if let Some(temporary) = temporary {
            let _ = self.remove(&temporary).await;
        }
    }
}

fn beside(target: &str) -> String {
    let name = format!(".{}.vortex", uuid::Uuid::now_v7().simple());
    join(parent(target).unwrap_or("/"), &name)
}

/// Un refus sans gravité est oublié, une coupure non.
fn optional<T>(result: FtpResult<T>) -> FtpResult<()> {
    match result {
        Err(error) if is_cut(&error) => Err(error),
        _ => Ok(()),
    }
}

async fn alive(mut client: Client) -> Option<Client> {
    matches!(timeout(DATA, client.noop()).await, Ok(Ok(()))).then_some(client)
}

async fn chmod(client: &mut Client, path: &str, mode: u32) -> FtpResult<()> {
    client.site(format!("CHMOD {mode:o} {path}")).await.map(drop)
}

/// Nature et taille de ce que `path` désigne, liens suivis.
async fn target(client: &mut Client, path: &str) -> FtpResult<Option<(FileKind, u64)>> {
    match client.cwd(path).await {
        Ok(()) => return Ok(Some((FileKind::Folder, 0))),
        Err(error) if is_cut(&error) => return Err(error),
        Err(_) => {}
    }
    match client.size(path).await {
        Ok(size) => Ok(Some((FileKind::File, size as u64))),
        Err(error) if is_cut(&error) => Err(error),
        Err(_) => Ok(None),
    }
}

/// Donne son nom au fichier complet. Quand le serveur refuse de remplacer d'un coup, l'ancien est mis de
/// côté, et remis en place si la suite échoue.
async fn settle_name(client: &mut Client, temporary: &str, target: &str, replaces: bool) -> FtpResult<()> {
    match client.rename(temporary, target).await {
        Err(error) if replaces && !is_cut(&error) => {
            let aside = beside(target);
            client.rename(target, &aside).await?;
            if let Err(error) = client.rename(temporary, target).await {
                let _ = client.rename(aside.as_str(), target).await;
                return Err(error);
            }
            optional(client.rm(&aside).await)
        }
        result => result,
    }
}

/// Date en temps universel, comme `MFMT` l'attend.
fn stamp(seconds: i64) -> Option<String> {
    let format = format_description!("[year][month][day][hour][minute][second]");
    OffsetDateTime::from_unix_timestamp(seconds).ok()?.format(&format).ok()
}

fn explain(error: &FtpError, path: &str) -> AppError {
    let name = name_of(path);
    let failed = |message: String, action: &str| AppError::new(ErrorCode::FileFailed, message).action(action);
    match status(error) {
        _ if is_cut(error) => interrupted(),
        Some(552 | 452) => failed(
            format!("Il n'y a plus de place pour « {name} » sur le serveur."),
            "Libérez de l'espace, ou demandez un quota plus grand.",
        ),
        Some(500..=504) => AppError::new(ErrorCode::FileFailed, "Ce serveur ne permet pas cette opération."),
        _ => failed(
            format!("Le serveur a refusé l'opération sur « {name} »."),
            "L'élément a pu disparaître, ou vos droits ne suffisent pas.",
        ),
    }
    .detail(technical(error))
}

/// Coupe un transfert où plus rien ne passe.
struct Timed<S> {
    inner: S,
    limit: Pin<Box<Sleep>>,
}

impl<S> Timed<S> {
    fn new(inner: S) -> Self {
        Self { inner, limit: Box::pin(tokio::time::sleep(STALLED)) }
    }

    fn watch<T>(&mut self, task: &mut Task<'_>, step: Poll<io::Result<T>>) -> Poll<io::Result<T>> {
        if step.is_ready() {
            self.limit.as_mut().reset(Instant::now() + STALLED);
            return step;
        }
        ready!(self.limit.as_mut().poll(task));
        Poll::Ready(Err(io::ErrorKind::TimedOut.into()))
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Timed<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        task: &mut Task<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let step = Pin::new(&mut self.inner).poll_read(task, into);
        self.watch(task, step)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Timed<S> {
    fn poll_write(mut self: Pin<&mut Self>, task: &mut Task<'_>, bytes: &[u8]) -> Poll<io::Result<usize>> {
        let step = Pin::new(&mut self.inner).poll_write(task, bytes);
        self.watch(task, step)
    }

    fn poll_flush(mut self: Pin<&mut Self>, task: &mut Task<'_>) -> Poll<io::Result<()>> {
        let step = Pin::new(&mut self.inner).poll_flush(task);
        self.watch(task, step)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, task: &mut Task<'_>) -> Poll<io::Result<()>> {
        let step = Pin::new(&mut self.inner).poll_shutdown(task);
        self.watch(task, step)
    }
}

enum Reading {
    Open(Timed<Data>),
    /// Tout est lu : reste à savoir si le serveur a tout envoyé.
    Closing(BoxFuture<'static, FtpResult<()>>),
    Done,
}

/// Fichier en cours de lecture. Sa fin n'est annoncée qu'après l'accord du serveur : une coupure ne passe
/// pas pour un fichier complet.
struct Download {
    ftp: Arc<Ftp>,
    state: Reading,
    lease: Option<Lease>,
}

impl AsyncRead for Download {
    fn poll_read(
        mut self: Pin<&mut Self>,
        task: &mut Task<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        loop {
            match &mut self.state {
                Reading::Open(data) => {
                    let before = into.filled().len();
                    ready!(Pin::new(data).poll_read(task, into))?;
                    if into.filled().len() > before || into.remaining() == 0 {
                        return Poll::Ready(Ok(()));
                    }
                    if let Reading::Open(data) = std::mem::replace(&mut self.state, Reading::Done) {
                        self.state = Reading::Closing(Box::pin(limited(COMMAND, data.inner.finish())));
                    }
                }
                Reading::Closing(work) => {
                    let result = ready!(work.as_mut().poll(task));
                    self.state = Reading::Done;
                    let lease = self.lease.take();
                    if result.as_ref().err().is_none_or(|error| !is_cut(error))
                        && let Some(lease) = lease
                    {
                        self.ftp.give_back(lease);
                    }
                    return Poll::Ready(result.map_err(io::Error::other));
                }
                Reading::Done => return Poll::Ready(Ok(())),
            }
        }
    }
}
