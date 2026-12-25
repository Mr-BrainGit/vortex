//! Ouverture d'une connexion, étape par étape à travers les bastions.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use russh::client::{self, DisconnectReason, Handle, Handler};
use russh::keys::{Algorithm, PublicKey, PublicKeyOrCertificate};
use russh::{Channel, ChannelMsg, Preferred, SshId, cipher, kex, mac};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::OnceCell;
use tokio::time::timeout;

use super::auth;
use super::colors::{PROBE, Shell};
use super::dialogue::{Answer, Connected, Dialogue, HostKeyAlert, Question, Step, Stop, unexpected};
use super::host_keys::{self, KnownKeys, Verdict};
use crate::error::{AppError, ErrorCode};
use crate::storage::{Database, Hop, Route};
use crate::vault::SecretSource;

/// Une coupure est détectée après trois signaux sans réponse.
const KEEPALIVE: Duration = Duration::from_secs(20);
/// Les couleurs sont un confort : elles ne doivent pas retarder un serveur lent.
const PROBE_LIMIT: Duration = Duration::from_secs(2);

pub struct Context {
    pub database: Arc<Database>,
    /// Dossier personnel : `~/.ssh/known_hosts` et les chemins de clés en dépendent.
    pub home: PathBuf,
    pub secrets: Arc<dyn SecretSource>,
}

/// Connexion identifiée. Plusieurs terminaux peuvent la partager.
pub struct Link {
    pub info: Connected,
    handle: Handle<Client>,
    lost: Arc<Mutex<Option<&'static str>>>,
    openssh: bool,
    shell: OnceCell<Option<Shell>>,
    /// Les connexions aux bastions doivent vivre aussi longtemps que celle-ci.
    _bastions: Vec<Handle<Client>>,
}

impl Link {
    pub fn is_open(&self) -> bool {
        !self.handle.is_closed()
    }

    /// Raison technique de la coupure, sans texte venant du serveur.
    pub fn lost(&self) -> Option<&'static str> {
        *self.lost.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Shell du compte, demandé une seule fois. Seul OpenSSH est interrogé : un équipement réseau
    /// peut couper la connexion quand on lui ouvre un second canal.
    pub async fn shell(&self) -> Option<Shell> {
        if !self.openssh {
            return None;
        }
        *self
            .shell
            .get_or_init(|| async {
                let shell = timeout(PROBE_LIMIT, self.probe()).await.ok().flatten();
                tracing::debug!(?shell, "shell distant");
                shell
            })
            .await
    }

    async fn probe(&self) -> Option<Shell> {
        Shell::from_probe(&self.run(PROBE, 4096).await?)
    }

    /// Exécute une commande hors du terminal et rend sa sortie, coupée à `limit` octets.
    /// `command` vient toujours de Vortex : aucune saisie ne doit y entrer.
    pub async fn run(&self, command: &str, limit: usize) -> Option<String> {
        let mut channel = self.handle.channel_open_session().await.ok()?;
        channel.exec(true, command).await.ok()?;
        let mut answer = Vec::new();
        // Jusqu'à la fermeture du canal : certains serveurs n'en acceptent qu'un à la fois.
        while let Some(message) = channel.wait().await {
            if let ChannelMsg::Data { data } = message {
                let room = limit.saturating_sub(answer.len()).min(data.len());
                answer.extend_from_slice(&data[..room]);
            }
        }
        Some(String::from_utf8_lossy(&answer).into_owned())
    }

    pub async fn open_channel(&self) -> Result<Channel<client::Msg>, AppError> {
        self.handle.channel_open_session().await.map_err(|error| {
            AppError::new(ErrorCode::SshProtocol, "Le serveur a refusé d'ouvrir un canal de plus.")
                .action("Il limite peut-être le nombre de sessions par connexion.")
                .detail(kind(&error))
        })
    }
}

#[derive(Default)]
struct Seen {
    openssh: bool,
    key: Option<PublicKey>,
    verdict: Option<Verdict>,
}

pub struct Client {
    known: KnownKeys,
    seen: Arc<Mutex<Seen>>,
    lost: Arc<Mutex<Option<&'static str>>>,
}

impl Handler for Client {
    type Error = russh::Error;

    /// Aucun accord n'est demandé ici : une clé qui n'est pas déjà connue coupe la connexion,
    /// avant tout envoi d'identifiant. La suite se décide dans `hop`.
    async fn check_server_key(&mut self, offered: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        let PublicKeyOrCertificate::PublicKey { key, .. } = offered else { return Ok(false) };
        let verdict = self.known.judge(key);
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.key = Some(key.clone());
        seen.verdict = Some(verdict);
        Ok(verdict == Verdict::Trusted)
    }

    async fn kex_done(
        &mut self,
        _: Option<&[u8]>,
        _: &russh::Names,
        session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.openssh = session.remote_sshid().starts_with(b"SSH-2.0-OpenSSH");
        Ok(())
    }

    async fn disconnected(&mut self, reason: DisconnectReason<Self::Error>) -> Result<(), Self::Error> {
        let mut lost = self.lost.lock().unwrap_or_else(PoisonError::into_inner);
        match reason {
            DisconnectReason::ReceivedDisconnect(_) => {
                *lost = Some("déconnexion par le serveur");
                Ok(())
            }
            DisconnectReason::Error(error) => {
                *lost = Some(kind(&error));
                Err(error)
            }
        }
    }
}

pub async fn connect(context: &Context, route: &Route, dialogue: &Dialogue) -> Result<Link, Stop> {
    let mut bastions: Vec<Handle<Client>> = Vec::new();
    let mut via = Vec::new();
    let last = route.hops.len().saturating_sub(1);
    for (index, step) in route.hops.iter().enumerate() {
        let (handle, seen, lost, address) = hop(context, step, bastions.last(), &via, dialogue).await?;
        let (handle, username) = auth::authenticate(handle, step, context, dialogue).await?;
        if index < last {
            bastions.push(handle);
            via.push(step.name.clone());
            continue;
        }
        let (key, openssh) = {
            let mut seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
            (seen.key.take(), seen.openssh)
        };
        let info = Connected {
            address,
            username,
            algorithm: key.as_ref().map(host_keys::algorithm),
            fingerprint: key.as_ref().map(host_keys::fingerprint),
            encrypted: true,
            via,
        };
        return Ok(Link { info, handle, lost, openssh, shell: OnceCell::new(), _bastions: bastions });
    }
    Err(AppError::invalid("Cette connexion n'a pas de serveur.").into())
}

/// Flux vers un service qui n'est pas SSH, en direct ou à travers des bastions.
pub struct Reached {
    pub stream: Box<dyn Stream>,
    pub address: Option<String>,
    pub via: Vec<String>,
    pub bastion: Option<Link>,
}

pub trait Stream: AsyncRead + AsyncWrite + Send + Sync + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Sync + Unpin> Stream for T {}

/// Joint la dernière étape de `route` sans rien lui envoyer. Seuls les bastions parlent SSH.
/// `bastion` : celui d'un essai précédent, pour ne pas s'y identifier une seconde fois.
pub async fn reach(
    context: &Context,
    route: &Route,
    dialogue: &Dialogue,
    bastion: Option<Link>,
) -> Result<Reached, Stop> {
    let Some((target, bastions)) = route.hops.split_last() else {
        return Err(AppError::invalid("Cette connexion n'a pas de serveur.").into());
    };
    let limit = Duration::from_secs(u64::from(target.timeout_seconds));
    if bastions.is_empty() {
        dialogue.step(&target.name, Step::Connecting);
        let stream = dial(target, limit).await?;
        let address = stream.peer_addr().ok().map(|address| address.ip().to_string());
        return Ok(Reached { stream: Box::new(stream), address, via: Vec::new(), bastion: None });
    }
    let bastion = match bastion.filter(Link::is_open) {
        Some(bastion) => bastion,
        None => connect(context, &Route { hops: bastions.to_vec(), ..route.clone() }, dialogue).await?,
    };
    let via: Vec<String> = bastions.iter().map(|hop| hop.name.clone()).collect();
    dialogue.step(&target.name, Step::Connecting);
    let stream =
        timeout(limit, tunnel(&bastion.handle, target, &via)).await.map_err(|_| silent(target))??;
    Ok(Reached { stream: Box::new(stream), address: None, via, bastion: Some(bastion) })
}

type Opened = (Handle<Client>, Arc<Mutex<Seen>>, Arc<Mutex<Option<&'static str>>>, Option<String>);

/// Joint un serveur et vérifie sa clé. Après l'accord de l'utilisateur, la connexion est
/// rouverte : elle n'aboutit que si le serveur présente encore exactement cette clé.
async fn hop(
    context: &Context,
    hop: &Hop,
    bastion: Option<&Handle<Client>>,
    via: &[String],
    dialogue: &Dialogue,
) -> Result<Opened, Stop> {
    let limit = Duration::from_secs(u64::from(hop.timeout_seconds));
    let known_hosts = context.home.join(".ssh").join("known_hosts");
    loop {
        dialogue.step(&hop.name, Step::Connecting);
        let known = KnownKeys::load(&context.database, &known_hosts, &hop.host, hop.port)?;
        let described = known.describe();
        let config = Arc::new(config(hop, &known));
        let seen = Arc::new(Mutex::new(Seen::default()));
        let lost = Arc::new(Mutex::new(None));
        let client = Client { known, seen: seen.clone(), lost: lost.clone() };

        let (result, address) = match bastion {
            Some(bastion) => {
                let stream = timeout(limit, tunnel(bastion, hop, via)).await.map_err(|_| silent(hop))??;
                (handshake(config, stream, client, limit).await, None)
            }
            None => {
                let stream = dial(hop, limit).await?;
                let address = stream.peer_addr().ok().map(|address| address.ip().to_string());
                (handshake(config, stream, client, limit).await, address)
            }
        };
        let (key, verdict) = {
            let seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
            (seen.key.clone(), seen.verdict)
        };
        match (result, verdict, key) {
            (Some(Ok(handle)), Some(Verdict::Trusted), _) => return Ok((handle, seen, lost, address)),
            (_, Some(Verdict::Unknown), Some(key)) => {
                let question = Question::HostKey {
                    server: hop.name.clone(),
                    address: address_of(hop),
                    algorithm: host_keys::algorithm(&key),
                    fingerprint: host_keys::fingerprint(&key),
                };
                if !matches!(dialogue.ask(question).await?, Answer::Trust) {
                    return Err(unexpected());
                }
                context.database.accept_host_key(&hop.host, hop.port, &host_keys::encode(&key))?;
            }
            (_, Some(verdict @ (Verdict::Changed | Verdict::Revoked)), Some(key)) => {
                tracing::warn!("clé d'hôte différente ou révoquée, connexion bloquée");
                let alert = HostKeyAlert {
                    server: hop.name.clone(),
                    address: address_of(hop),
                    known: described,
                    algorithm: host_keys::algorithm(&key),
                    fingerprint: host_keys::fingerprint(&key),
                    revoked: verdict == Verdict::Revoked,
                };
                return Err(Stop::HostKey {
                    alert: Box::new(alert),
                    offered: host_keys::encode(&key),
                    host: hop.host.clone(),
                    port: hop.port,
                });
            }
            (Some(Err(error)), ..) => return Err(handshake_error(&error, hop).into()),
            (None, ..) => return Err(silent(hop).into()),
            _ => return Err(handshake_error(&russh::Error::UnknownKey, hop).into()),
        }
    }
}

/// `None` si le délai est dépassé.
async fn handshake(
    config: Arc<client::Config>,
    stream: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
    client: Client,
    limit: Duration,
) -> Option<Result<Handle<Client>, russh::Error>> {
    timeout(limit, client::connect_stream(config, stream, client)).await.ok()
}

async fn tunnel(
    bastion: &Handle<Client>,
    hop: &Hop,
    via: &[String],
) -> Result<russh::ChannelStream<client::Msg>, AppError> {
    let channel = bastion
        .channel_open_direct_tcpip(hop.host.as_str(), u32::from(hop.port), "127.0.0.1", 0)
        .await
        .map_err(|error| {
            let name = via.last().map_or("", String::as_str);
            AppError::new(
                ErrorCode::SshUnreachable,
                format!("« {name} » n'a pas pu joindre « {} ».", hop.name),
            )
            .action("Vérifiez l'adresse vue depuis ce bastion, et qu'il autorise les redirections.")
            .detail(kind(&error))
        })?;
    Ok(channel.into_stream())
}

pub async fn dial(hop: &Hop, limit: Duration) -> Result<TcpStream, AppError> {
    let work = async {
        let addresses: Vec<_> = tokio::net::lookup_host((hop.host.as_str(), hop.port))
            .await
            .map_err(|_| {
                AppError::new(
                    ErrorCode::SshUnreachable,
                    format!("L'hôte de « {} » est introuvable.", hop.name),
                )
                .action("Vérifiez son orthographe, votre DNS ou votre VPN.")
            })?
            .collect();
        TcpStream::connect(addresses.as_slice()).await.map_err(|error| {
            let refused = error.kind() == std::io::ErrorKind::ConnectionRefused;
            let (message, action) = if refused {
                ("refuse la connexion sur ce port.", "Vérifiez le port, et que le service y est démarré.")
            } else {
                ("est injoignable.", "Vérifiez votre réseau, votre VPN ou le pare-feu.")
            };
            AppError::new(ErrorCode::SshUnreachable, format!("« {} » {message}", hop.name))
                .action(action)
                .detail(error.kind().to_string())
        })
    };
    let stream = timeout(limit, work).await.map_err(|_| silent(hop))??;
    // Chaque frappe part tout de suite.
    let _ = stream.set_nodelay(true);
    Ok(stream)
}

fn config(hop: &Hop, known: &KnownKeys) -> client::Config {
    let mut preferred = Preferred::default();
    let mut keys: Vec<Algorithm> = preferred.key.to_vec();
    if hop.legacy_algorithms {
        preferred.kex = extended(&preferred.kex, &[kex::DH_GEX_SHA1, kex::DH_G14_SHA1, kex::DH_G1_SHA1]);
        preferred.cipher =
            extended(&preferred.cipher, &[cipher::AES_256_CBC, cipher::AES_192_CBC, cipher::AES_128_CBC]);
        preferred.mac = extended(&preferred.mac, &[mac::HMAC_SHA1_ETM, mac::HMAC_SHA1]);
    } else {
        // Signature SHA-1.
        keys.retain(|algorithm| *algorithm != Algorithm::Rsa { hash: None });
    }
    // Demander d'abord le type de clé déjà connu, pour pouvoir la comparer.
    let familiar = |algorithm: &Algorithm| {
        known.keys.iter().any(|known| match (known.key.algorithm(), algorithm) {
            (Algorithm::Rsa { .. }, Algorithm::Rsa { .. }) => true,
            (known, algorithm) => known == *algorithm,
        })
    };
    keys.sort_by_key(|algorithm| !familiar(algorithm));
    preferred.key = Cow::Owned(keys);

    let mut config = client::Config::default();
    config.client_id = SshId::Standard(Cow::Borrowed("SSH-2.0-Vortex"));
    config.preferred = preferred;
    config.keepalive_interval = Some(KEEPALIVE);
    config.nodelay = true;
    config
}

fn extended<T: Clone>(names: &[T], more: &[T]) -> Cow<'static, [T]>
where
    [T]: ToOwned<Owned = Vec<T>>,
{
    Cow::Owned([names, more].concat())
}

pub fn address_of(hop: &Hop) -> String {
    match (hop.port, hop.host.contains(':')) {
        (22, _) => hop.host.clone(),
        (port, true) => format!("[{}]:{port}", hop.host),
        (port, false) => format!("{}:{port}", hop.host),
    }
}

fn silent(hop: &Hop) -> AppError {
    AppError::new(ErrorCode::SshUnreachable, format!("« {} » n'a pas répondu à temps.", hop.name))
        .action("Vérifiez l'adresse, votre VPN ou le pare-feu. Le délai se règle dans la connexion.")
}

fn handshake_error(error: &russh::Error, hop: &Hop) -> AppError {
    let name = &hop.name;
    match error {
        russh::Error::NoCommonAlgo { .. } if !hop.legacy_algorithms => AppError::new(
            ErrorCode::SshProtocol,
            format!("« {name} » ne propose que des algorithmes anciens."),
        )
        .action("Mettez son service SSH à jour, ou autorisez-les pour cette connexion seulement."),
        russh::Error::NoCommonAlgo { .. } => AppError::new(
            ErrorCode::SshProtocol,
            format!("Vortex et « {name} » n'ont aucun algorithme en commun."),
        ),
        _ => AppError::new(ErrorCode::SshProtocol, format!("La connexion à « {name} » a échoué."))
            .action("Vérifiez que ce port est bien celui d'un service SSH."),
    }
    .detail(kind(error))
}

/// Nature de l'erreur sans son contenu, qui peut citer un hôte ou un chemin.
pub fn kind(error: &russh::Error) -> &'static str {
    use russh::Error as E;
    match error {
        E::NoCommonAlgo { .. } => "aucun algorithme commun",
        E::Version => "réponse qui n'est pas du SSH",
        E::Kex | E::KexInit => "échange de clés refusé",
        E::PacketAuth | E::DecryptionError | E::WrongServerSig => "données altérées pendant le transport",
        E::KeepaliveTimeout | E::InactivityTimeout | E::ConnectionTimeout => "plus aucune réponse du serveur",
        E::HUP | E::Disconnect | E::SendError | E::RecvError => "connexion fermée par le serveur",
        E::ChannelOpenFailure(_) => "ouverture refusée par le serveur",
        E::IO(_) => "réseau coupé",
        _ => "erreur du protocole SSH",
    }
}
