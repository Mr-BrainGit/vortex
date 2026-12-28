//! Sessions ouvertes. Chacune a sa propre tâche : une session lente ou en erreur n'en bloque aucune autre.

// Ces tests lancent `sshd` et règlent des droits Unix.
#[cfg(unix)]
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use futures_util::FutureExt;
use tokio::sync::{Notify, mpsc, watch};
use zeroize::Zeroizing;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::files::{Remote, ftp};
use crate::monitor::{self, Metrics, Reading, Sample, System};
use crate::plain::{self, Breaks};
use crate::secret::Secret;
use crate::ssh::dialogue::{Answer, Dialogue, HostKeyAlert, Outcome, SessionEvent, Sink, Step, Stop};
use crate::ssh::{self, Backlog, Context, End, Input, Link, Prompts, Share, Size, TerminalOptions};
use crate::storage::{Database, Protocol, Route, SessionState};
use crate::{rdp, vnc};

pub enum Purpose {
    /// Terminal d'une connexion enregistrée. `share` reprend la connexion d'une session ouverte
    /// vers le même serveur, sans nouvelle identification.
    Terminal { connection_id: String, share: Option<String> },
    /// Explorateur de fichiers, sans terminal. `share` a le même sens.
    Files { connection_id: String, share: Option<String> },
    /// Écran distant.
    Screen { connection_id: String },
    /// S'arrête dès que l'identification réussit.
    Test,
}

pub struct Request {
    pub id: String,
    pub route: Route,
    pub purpose: Purpose,
    pub size: Size,
}

struct Entry {
    connection_id: Option<String>,
    answers: mpsc::Sender<(u32, Answer)>,
    keys: mpsc::UnboundedSender<Zeroizing<String>>,
    /// Commandes de l'écran distant, déjà dans la forme du protocole.
    bytes: mpsc::UnboundedSender<Vec<u8>>,
    shares: mpsc::UnboundedSender<Share>,
    size: watch::Sender<Size>,
    backlog: Backlog,
    prompts: Prompts,
    cancel: Notify,
    breaks: Breaks,
    opened: AtomicBool,
    /// Présent tant que la session est ouverte, si elle passe par SSH.
    link: Mutex<Option<Arc<Link>>>,
    /// Canal de fichiers, ouvert à la première demande.
    files: tokio::sync::Mutex<Option<Arc<Remote>>>,
    /// Dernière mesure demandée. Une seule à la fois par serveur.
    monitored: tokio::sync::Mutex<Option<(System, Sample)>>,
}

impl Entry {
    fn open_link(&self) -> AppResult<Arc<Link>> {
        lock(&self.link).clone().filter(|link| link.is_open()).ok_or_else(|| {
            AppError::new(ErrorCode::SshInterrupted, "Cette session n'est plus connectée.")
                .action("Reconnectez-la, puis réessayez.")
        })
    }
}

/// Clé présentée par un serveur dont la connexion a été bloquée.
struct Blocked {
    host: String,
    port: u16,
    offered: String,
    fingerprint: String,
}

#[derive(Default)]
pub struct Sessions {
    entries: Mutex<HashMap<String, Arc<Entry>>>,
    blocked: Mutex<HashMap<String, Blocked>>,
}

const LINK_CHECK: Duration = Duration::from_millis(500);
const MEASURE_LIMIT: Duration = Duration::from_secs(15);
const MAX_MEASURE: usize = 256 * 1024;

fn lost(link: &Link, route: &Route) -> AppError {
    tracing::info!(cause = link.lost(), "session coupée");
    match link.lost() {
        Some(cause) => cut(route).detail(cause),
        None => cut(route),
    }
}

fn cut(route: &Route) -> AppError {
    let name = route.hops.last().map_or("", |hop| hop.name.as_str());
    AppError::new(ErrorCode::SshInterrupted, format!("La connexion à « {name} » a été coupée.")).action(
        match route.protocol {
            Protocol::Serial => "Vérifiez le câble, puis reconnectez-vous.",
            _ => "Vérifiez votre réseau, puis reconnectez-vous.",
        },
    )
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn broken() -> AppError {
    tracing::error!("session interrompue par une erreur interne");
    AppError::new(ErrorCode::Internal, "Cette session s'est arrêtée sur une erreur interne de Vortex.")
        .action("Reconnectez-vous. Vos autres sessions ne sont pas touchées.")
}

/// Écran ouvert, prêt à être montré.
enum Shown {
    Vnc(Box<vnc::Screen>),
    Rdp(Box<rdp::Screen>),
}

impl Sessions {
    /// Rend la main aussitôt : la suite arrive par `sink`. Doit être appelée dans un contexte Tokio.
    pub fn open(self: &Arc<Self>, request: Request, context: Context, sink: Arc<dyn Sink>) -> AppResult<()> {
        let Request { id, route, purpose, size } = request;
        let (answers, answered) = mpsc::channel(4);
        let (keys, typed) = mpsc::unbounded_channel();
        let (bytes, commands) = mpsc::unbounded_channel();
        let (shares, shared) = mpsc::unbounded_channel();
        let (resize, resized) = watch::channel(size);
        let connection_id = match &purpose {
            Purpose::Terminal { connection_id, .. }
            | Purpose::Files { connection_id, .. }
            | Purpose::Screen { connection_id } => Some(connection_id.clone()),
            Purpose::Test => None,
        };
        let entry = Arc::new(Entry {
            connection_id,
            answers,
            keys,
            bytes,
            shares,
            size: resize,
            backlog: Backlog::default(),
            prompts: Prompts::default(),
            cancel: Notify::new(),
            breaks: Breaks::new(),
            opened: AtomicBool::new(false),
            link: Mutex::new(None),
            files: tokio::sync::Mutex::default(),
            monitored: tokio::sync::Mutex::default(),
        });
        {
            let mut entries = lock(&self.entries);
            if entries.contains_key(&id) {
                return Err(AppError::invalid("Cette session est déjà ouverte."));
            }
            entries.insert(id.clone(), entry.clone());
        }
        lock(&self.blocked).remove(&id);
        let sessions = self.clone();
        tokio::spawn(async move {
            let dialogue = Dialogue::new(sink.clone(), answered);
            let input = Input { shares: shared, keys: typed, size: resized };
            let mut record = None;
            let work =
                sessions.run(&entry, &route, &purpose, &context, &dialogue, (input, commands), &mut record);
            // Une bibliothèque prise en défaut par un serveur ferme cette session, sans la laisser en suspens.
            let work = AssertUnwindSafe(work).catch_unwind();
            let result = tokio::select! {
                result = work => result.unwrap_or_else(|_| Err(Stop::Error(broken()))),
                () = entry.cancel.notified() => Err(Stop::Cancelled),
            };
            entry.opened.store(false, Ordering::Relaxed);
            lock(&entry.link).take();
            entry.files.lock().await.take();
            lock(&sessions.entries).remove(&id);
            let ended = sessions.conclude(&id, &purpose, record, result, &context.database, &route);
            sink.event(ended);
        });
        Ok(())
    }

    #[expect(clippy::too_many_arguments, reason = "appelée une seule fois, par `open`")]
    async fn run(
        &self,
        entry: &Entry,
        route: &Route,
        purpose: &Purpose,
        context: &Context,
        dialogue: &Dialogue,
        (input, commands): (Input, mpsc::UnboundedReceiver<Vec<u8>>),
        record: &mut Option<String>,
    ) -> Result<End, Stop> {
        let sink = dialogue.sink().clone();
        if route.protocol.is_ftp() {
            let (ftp, info) = ftp::open(context, route, dialogue).await?;
            if let Purpose::Files { connection_id, .. } = purpose {
                *entry.files.lock().await = Some(Arc::new(Remote::Ftp(ftp.clone())));
                *record = context.database.session_started(connection_id).ok();
                entry.opened.store(true, Ordering::Relaxed);
                sink.event(SessionEvent::Connected { info });
                ftp.lost().await;
                return Err(Stop::Error(cut(route)));
            }
            sink.event(SessionEvent::Connected { info });
            return Ok(End::Exited(None));
        }
        if route.protocol.has_screen() {
            let mut input = input;
            let screen = match route.protocol {
                Protocol::Rdp => {
                    Shown::Rdp(Box::new(rdp::open(context, route, dialogue, &mut input.size).await?))
                }
                _ => Shown::Vnc(Box::new(vnc::open(context, route, dialogue).await?)),
            };
            let info = match &screen {
                Shown::Rdp(screen) => &screen.info,
                Shown::Vnc(screen) => &screen.info,
            };
            sink.event(SessionEvent::Connected { info: info.clone() });
            let Purpose::Screen { connection_id } = purpose else { return Ok(End::Exited(None)) };
            *record = context.database.session_started(connection_id).ok();
            entry.opened.store(true, Ordering::Relaxed);
            let end = match screen {
                Shown::Rdp(screen) => screen.run(commands, input, &entry.backlog, &*sink).await?,
                Shown::Vnc(screen) => screen.run(commands, &entry.backlog, &*sink).await?,
            };
            if matches!(end, End::Lost) {
                return Err(Stop::Error(cut(route)));
            }
            return Ok(end);
        }
        if !route.protocol.is_ssh() {
            let plain = plain::open(context, route, dialogue).await?;
            sink.event(SessionEvent::Connected { info: plain.info.clone() });
            let connection_id = match purpose {
                Purpose::Terminal { connection_id, .. } => connection_id,
                Purpose::Files { .. } | Purpose::Screen { .. } | Purpose::Test => {
                    return Ok(End::Exited(None));
                }
            };
            *record = context.database.session_started(connection_id).ok();
            entry.opened.store(true, Ordering::Relaxed);
            let options = TerminalOptions {
                encoding: route.encoding,
                startup_command: route.startup_command.as_deref(),
                colors: None,
                prompts: &entry.prompts,
            };
            let end = plain.run(options, input, &entry.breaks, &entry.backlog, &*sink).await?;
            if matches!(end, End::Lost) {
                return Err(Stop::Error(cut(route)));
            }
            return Ok(end);
        }
        let (connection_id, share, terminal) = match purpose {
            Purpose::Terminal { connection_id, share } => (connection_id, share, true),
            Purpose::Files { connection_id, share } => (connection_id, share, false),
            Purpose::Screen { .. } | Purpose::Test => {
                let link = ssh::connect(context, route, dialogue).await?;
                sink.event(SessionEvent::Connected { info: link.info.clone() });
                return Ok(End::Exited(None));
            }
        };
        let shared = share.as_ref().and_then(|id| self.link(id, connection_id));
        let reused = shared.is_some();
        let link = match shared {
            Some(link) => link,
            None => Arc::new(ssh::connect(context, route, dialogue).await?),
        };
        if let Some(target) = route.hops.last() {
            dialogue.step(&target.name, if terminal { Step::OpeningTerminal } else { Step::OpeningFiles });
        }
        if !terminal {
            *entry.files.lock().await = Some(Remote::open(link.clone()).await?);
            // L'historique suit les connexions : celle d'un terminal ouvert y figure déjà.
            if !reused {
                *record = context.database.session_started(connection_id).ok();
            }
            entry.opened.store(true, Ordering::Relaxed);
            *lock(&entry.link) = Some(link.clone());
            sink.event(SessionEvent::Connected { info: link.info.clone() });
            while link.is_open() {
                tokio::time::sleep(LINK_CHECK).await;
            }
            return Err(Stop::Error(lost(&link, route)));
        }
        let colors = context.database.settings().is_ok_and(|settings| settings.terminal_colors);
        let colors = if colors { link.shell().await } else { None };
        let channel = link.open_channel().await?;
        let opened = || {
            // L'historique est un confort : son échec ne ferme pas la session.
            match context.database.session_started(connection_id) {
                Ok(id) => *record = Some(id),
                Err(error) => tracing::error!(code = ?error.code, "début de session non enregistré"),
            }
            entry.opened.store(true, Ordering::Relaxed);
            *lock(&entry.link) = Some(link.clone());
            sink.event(SessionEvent::Connected { info: link.info.clone() });
        };
        let options = TerminalOptions {
            encoding: route.encoding,
            startup_command: route.startup_command.as_deref(),
            colors,
            prompts: &entry.prompts,
        };
        let end = ssh::run_terminal(channel, options, input, &entry.backlog, &*sink, opened).await?;
        if matches!(end, End::Lost) {
            return Err(Stop::Error(lost(&link, route)));
        }
        Ok(end)
    }

    fn conclude(
        &self,
        id: &str,
        purpose: &Purpose,
        record: Option<String>,
        result: Result<End, Stop>,
        database: &Database,
        route: &Route,
    ) -> SessionEvent {
        let opened = record.is_some();
        let interrupted =
            opened || matches!(&result, Err(Stop::Error(e)) if e.code == ErrorCode::SshInterrupted);
        let failed = if interrupted { Outcome::Interrupted } else { Outcome::Failed };
        let ended = |outcome, exit_status, error, host_key: Option<HostKeyAlert>| SessionEvent::Ended {
            outcome,
            exit_status,
            error,
            host_key,
        };
        let cancelled = matches!(result, Err(Stop::Cancelled));
        let (outcome, event) = match result {
            Ok(End::Exited(status)) => (Outcome::Closed, ended(Outcome::Closed, status, None, None)),
            Ok(End::Lost) => (failed, ended(failed, None, None, None)),
            Err(Stop::Cancelled) => (Outcome::Closed, ended(Outcome::Closed, None, None, None)),
            Err(Stop::Error(error)) => {
                tracing::info!(code = ?error.code, detail = error.detail, hops = route.hops.len(), "session en échec");
                (failed, ended(failed, None, Some(error), None))
            }
            Err(Stop::HostKey { alert, offered, host, port }) => {
                let fingerprint = alert.fingerprint.clone();
                if !alert.revoked {
                    lock(&self.blocked).insert(id.to_owned(), Blocked { host, port, offered, fingerprint });
                }
                let error = AppError::new(
                    ErrorCode::SshHostKey,
                    format!("La clé d'hôte de « {} » a changé.", alert.server),
                );
                (Outcome::Failed, ended(Outcome::Failed, None, Some(error), Some(*alert)))
            }
        };
        // Un explorateur qui réutilise une connexion ne laisse pas de trace dans l'historique.
        let kept = match purpose {
            Purpose::Terminal { connection_id, .. } => Some(connection_id),
            Purpose::Files { connection_id, share: None } | Purpose::Screen { connection_id } => {
                Some(connection_id)
            }
            Purpose::Files { connection_id, .. } if opened => Some(connection_id),
            Purpose::Files { .. } | Purpose::Test => None,
        };
        if let Some(connection_id) = kept {
            let state = match outcome {
                Outcome::Closed => SessionState::Closed,
                Outcome::Failed => SessionState::Failed,
                Outcome::Interrupted => SessionState::Interrupted,
            };
            let recorded = match record {
                Some(record) => database.session_ended(&record, state),
                // Abandonnée avant d'aboutir : rien ne s'est passé sur le serveur.
                None if cancelled => Ok(()),
                None => database
                    .session_started(connection_id)
                    .and_then(|record| database.session_ended(&record, state)),
            };
            if let Err(error) = recorded {
                tracing::error!(code = ?error.code, "fin de session non enregistrée");
            }
        }
        event
    }

    fn link(&self, id: &str, connection_id: &str) -> Option<Arc<Link>> {
        let entry = lock(&self.entries).get(id).cloned()?;
        let same = entry.connection_id.as_deref() == Some(connection_id);
        let link = lock(&entry.link).clone();
        link.filter(|link| same && link.is_open())
    }

    /// Fichiers du serveur d'une session, terminal ou explorateur. Le canal est rouvert s'il a été coupé
    /// alors que la connexion tient encore.
    pub async fn files(&self, id: &str) -> AppResult<Arc<Remote>> {
        let entry = self.entry(id)?;
        let mut files = entry.files.lock().await;
        if let Some(remote) = files.as_ref().filter(|remote| remote.is_open()) {
            return Ok(remote.clone());
        }
        let remote = Remote::open(entry.open_link()?).await?;
        *files = Some(remote.clone());
        Ok(remote)
    }

    /// Mesure le serveur d'une session. Appelée seulement quand l'utilisateur a demandé la supervision.
    pub async fn measure(&self, id: &str) -> AppResult<Metrics> {
        let entry = self.entry(id)?;
        let mut monitored = entry.monitored.lock().await;
        let link = entry.open_link()?;
        let slow = || {
            AppError::new(ErrorCode::SshProtocol, "Le serveur n'a pas répondu aux commandes de mesure.")
                .action("Il refuse peut-être d'exécuter une commande hors du terminal.")
        };
        let work = async {
            let system = match &*monitored {
                Some((system, _)) => *system,
                None => {
                    let answer = link.run(monitor::PROBE, 256).await.ok_or_else(slow)?;
                    System::from_probe(&answer).ok_or_else(|| {
                        AppError::invalid(
                            "La supervision n'est pas disponible pour le système de ce serveur.",
                        )
                        .action("Elle demande Linux, macOS ou un autre système Unix.")
                    })?
                }
            };
            let answer = link.run(&system.script(), MAX_MEASURE).await.ok_or_else(slow)?;
            Ok::<_, AppError>((system, Sample { at: Instant::now(), reading: Reading::parse(&answer) }))
        };
        let (system, sample) = tokio::time::timeout(MEASURE_LIMIT, work).await.map_err(|_| slow())??;
        let metrics = monitor::metrics(monitored.as_ref().map(|(_, before)| before), &sample);
        *monitored = Some((system, sample));
        Ok(metrics)
    }

    fn entry(&self, id: &str) -> AppResult<Arc<Entry>> {
        lock(&self.entries).get(id).cloned().ok_or_else(|| AppError::missing("Cette session est fermée."))
    }

    pub fn answer(&self, id: &str, question: u32, answer: Answer) -> AppResult<()> {
        self.entry(id)?
            .answers
            .try_send((question, answer))
            .map_err(|_| AppError::invalid("Cette session n'attend pas de réponse."))
    }

    pub fn write(&self, id: &str, keys: String) -> AppResult<()> {
        let entry = self.entry(id)?;
        // Une saisie commencée à la main ne doit pas se mélanger à un secret du coffre.
        // Une réponse automatique du terminal, elle, commence par un échappement.
        if !keys.starts_with('\x1b') {
            entry.prompts.withdraw();
        }
        // Une frappe partie juste avant la fin de la session n'est pas une erreur.
        let _ = entry.keys.send(Zeroizing::new(keys));
        Ok(())
    }

    /// Commande d'un écran distant.
    pub fn send(&self, id: &str, bytes: Vec<u8>) -> AppResult<()> {
        let _ = self.entry(id)?.bytes.send(bytes);
        Ok(())
    }

    pub fn share(&self, id: &str, share: Share) -> AppResult<()> {
        let _ = self.entry(id)?.shares.send(share);
        Ok(())
    }

    /// Répond à la question `prompt` de ce terminal, et à elle seule. Rend sa connexion.
    pub fn answer_prompt(&self, id: &str, prompt: u32, password: &Secret) -> AppResult<Option<String>> {
        let entry = self.entry(id)?;
        // Un retour à la ligne caché enverrait la suite comme une commande.
        if password.expose().chars().any(char::is_control) {
            return Err(AppError::invalid("Ce secret contient des caractères qu'un mot de passe n'a pas."));
        }
        if !entry.prompts.take(prompt) {
            return Err(AppError::invalid("Le serveur n'attend plus ce mot de passe.")
                .action("Rien n'a été envoyé. Relancez la commande."));
        }
        let _ = entry.keys.send(Zeroizing::new(format!("{}\r", password.expose())));
        tracing::info!("mot de passe du coffre envoyé à la demande de l'utilisateur");
        Ok(entry.connection_id.clone())
    }

    pub fn interrupt(&self, id: &str) -> AppResult<()> {
        self.entry(id)?.breaks.notify_one();
        Ok(())
    }

    pub fn resize(&self, id: &str, size: Size) -> AppResult<()> {
        self.entry(id)?.size.send_if_modified(|current| {
            let changed = *current != size;
            *current = size;
            changed
        });
        Ok(())
    }

    /// `bytes` ont été affichés : la lecture peut reprendre.
    pub fn acknowledge(&self, id: &str, bytes: usize) {
        if let Ok(entry) = self.entry(id) {
            entry.backlog.acknowledge(bytes);
        }
    }

    /// Ferme la session, ou abandonne sa connexion en cours. Sans effet si elle est déjà finie.
    pub fn close(&self, id: &str) {
        lock(&self.blocked).remove(id);
        if let Ok(entry) = self.entry(id) {
            entry.cancel.notify_one();
        }
    }

    pub fn close_all(&self) {
        lock(&self.blocked).clear();
        for entry in lock(&self.entries).values() {
            entry.cancel.notify_one();
        }
    }

    /// Terminaux ouverts en ce moment.
    pub fn open_count(&self) -> usize {
        lock(&self.entries).values().filter(|entry| entry.opened.load(Ordering::Relaxed)).count()
    }

    /// Remplace la clé connue par celle qui a été présentée et comparée, et par aucune autre.
    pub fn replace_host_key(&self, id: &str, fingerprint: &str, database: &Database) -> AppResult<()> {
        let mut blocked = lock(&self.blocked);
        let Some(key) = blocked.get(id).filter(|key| key.fingerprint == fingerprint) else {
            return Err(AppError::missing("Cette clé d'hôte n'attend plus de décision."));
        };
        database.accept_host_key(&key.host, key.port, &key.offered)?;
        blocked.remove(id);
        tracing::warn!("clé d'hôte remplacée par l'utilisateur");
        Ok(())
    }
}
