//! Écran distant par VNC (RFC 6143). Le cœur joint le serveur, vérifie son certificat et s'identifie :
//! l'interface ne voit ni mot de passe ni réseau, seulement les images et ses propres commandes.

mod handshake;

use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::timeout;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::login::Login;
use crate::network::trust::Guard;
use crate::secret::Secret;
use crate::ssh::dialogue::{Connected, Dialogue, Sink, Step, Stop};
use crate::ssh::{self, Backlog, Context, End, Link, Stream};
use crate::storage::{Hop, Route};
use handshake::{Met, Need, Verdict};

pub const PORT: u16 = 5900;
const READ: usize = 64 * 1024;
const WRITE_LIMIT: Duration = Duration::from_secs(30);
/// Au-delà, le serveur a pu se lasser d'attendre le mot de passe : la connexion est reprise.
const PATIENCE: Duration = Duration::from_secs(5);

pub struct Screen {
    pub info: Connected,
    stream: Box<dyn Stream>,
    /// La connexion au bastion doit vivre aussi longtemps que l'écran.
    _bastion: Option<Link>,
}

/// Joint le serveur et s'identifie. L'échange s'arrête juste avant le choix de partager l'écran.
pub async fn open(context: &Context, route: &Route, dialogue: &Dialogue) -> Result<Screen, Stop> {
    let hop = route.hops.last().ok_or_else(|| AppError::invalid("Cette connexion n'a pas de serveur."))?;
    let guard = Guard::new(&context.database, hop)?;
    let limit = Duration::from_secs(u64::from(hop.timeout_seconds));
    let mut bastion = None;
    let mut login: Option<Login<'_>> = None;
    let mut password: Option<Secret> = None;
    let (mut refused, mut classic) = (false, false);
    loop {
        let reached = ssh::reach(context, route, dialogue, bastion.take()).await?;
        bastion = reached.bastion;
        let private = !reached.via.is_empty();
        let met = timeout(limit, handshake::meet(reached.stream, &guard, hop, private, classic)).await;
        let mut peer = match met.unwrap_or_else(|_| Err(silent(hop))) {
            Ok(Met::Peer(peer)) => peer,
            Ok(Met::Classic) => {
                classic = true;
                continue;
            }
            Err(error) => {
                if guard.ask(&context.database, dialogue, hop).await? {
                    continue;
                }
                return Err(error.into());
            }
        };
        dialogue.step(&hop.name, Step::Authenticating);
        if peer.need != Need::Nothing && password.is_none() {
            let asked = Instant::now();
            let login = match &mut login {
                Some(login) => login,
                None if peer.need == Need::Account => {
                    login.insert(Login::new(hop, &address(hop), context, dialogue).await?)
                }
                None => login.insert(Login::without_user(hop, &address(hop), context, dialogue)),
            };
            password = Some(login.password(refused).await?);
            if asked.elapsed() > PATIENCE {
                continue;
            }
        }
        let user = login.as_ref().map_or("", |login| login.user.as_str());
        let secret = password.as_ref().map_or("", |secret| secret.expose());
        let answered = timeout(limit, peer.identify(user, secret)).await;
        match answered.unwrap_or_else(|_| Err(silent(hop)))? {
            Verdict::Accepted => {}
            Verdict::Refused(reason) => {
                // Un refus sans mot de passe à corriger, ou un compte bloqué après trop d'essais.
                if peer.need == Need::Nothing || handshake::blocked(&reason) {
                    return Err(refusal(hop, reason).into());
                }
                (password, refused) = (None, true);
                continue;
            }
        }
        let info = Connected {
            address: reached.address,
            username: user.to_owned(),
            encrypted: peer.encrypted,
            via: reached.via,
            ..Connected::default()
        };
        if let Some(login) = &mut login {
            login.remember().await;
        }
        return Ok(Screen { info, stream: peer.stream, _bastion: bastion });
    }
}

fn address(hop: &Hop) -> String {
    if hop.port == PORT { hop.host.clone() } else { format!("{}:{}", hop.host, hop.port) }
}

fn silent(hop: &Hop) -> AppError {
    AppError::new(ErrorCode::SshUnreachable, format!("« {} » ne répond pas à temps.", hop.name))
        .action("Vérifiez votre réseau, puis réessayez.")
}

fn refusal(hop: &Hop, reason: String) -> AppError {
    AppError::new(ErrorCode::SshAuthentication, format!("« {} » refuse la connexion.", hop.name))
        .action("Attendez un moment avant de réessayer, ou vérifiez les réglages du serveur VNC.")
        .detail(reason)
}

impl Screen {
    /// Fait passer les octets dans les deux sens, au rythme de l'affichage.
    pub async fn run(
        self,
        mut input: UnboundedReceiver<Vec<u8>>,
        backlog: &Backlog,
        sink: &dyn Sink,
    ) -> AppResult<End> {
        let (mut from, mut to) = tokio::io::split(self.stream);
        let show = async {
            let mut buffer = vec![0; READ];
            loop {
                let count = match from.read(&mut buffer).await {
                    Ok(0) | Err(_) => return End::Lost,
                    Ok(count) => count,
                };
                if !sink.output(buffer[..count].to_vec()) {
                    return End::Exited(None);
                }
                backlog.sent(count).await;
            }
        };
        let send = async {
            while let Some(bytes) = input.recv().await {
                let work = async {
                    to.write_all(&bytes).await?;
                    to.flush().await
                };
                if !matches!(timeout(WRITE_LIMIT, work).await, Ok(Ok(()))) {
                    return End::Lost;
                }
            }
            End::Exited(None)
        };
        Ok(tokio::select! {
            end = show => end,
            end = send => end,
        })
    }
}
