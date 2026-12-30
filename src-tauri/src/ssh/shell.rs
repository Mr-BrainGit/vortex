//! Terminal distant : saisie, sortie, dimensions et fin de session.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::Poll;
use std::time::Duration;

use encoding_rs::{Decoder, Encoder};
use russh::{Channel, ChannelMsg, ChannelReadHalf, ChannelWriteHalf, client};
use tokio::sync::{Notify, mpsc, watch};
use tokio::time::{Instant, sleep, sleep_until};
use zeroize::Zeroizing;

use super::colors::{DONE, Shell, at_prompt};
use super::dialogue::{SessionEvent, Sink};
use super::link::kind;
use super::pace::Pace;
use super::prompts::{Prompts, Watcher};
use crate::error::{AppError, ErrorCode};
use crate::storage::Encoding;

/// Sortie envoyée mais pas encore affichée. Au-delà, la lecture s'arrête et le serveur attend.
const HIGH_WATER: usize = 1024 * 1024;
const LOW_WATER: usize = 256 * 1024;
const BATCH: usize = 64 * 1024;
/// Attente de la première invite, puis silence qui la confirme, puis durée des réglages.
const PROMPT_LIMIT: Duration = Duration::from_secs(5);
const PROMPT_QUIET: Duration = Duration::from_millis(120);
/// Silence qui distingue une question d'un texte en train de défiler.
const QUESTION_QUIET: Duration = Duration::from_millis(150);
const SETUP_LIMIT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub columns: u16,
    pub rows: u16,
}

/// Partage automatique du presse-papiers avec un écran distant.
pub enum Share {
    /// L'écran a le clavier. Avec le texte copié ici, s'il peut être proposé.
    On(Option<Zeroizing<String>>),
    Off,
}

/// Côté interface d'un terminal.
pub struct Input {
    /// Presse-papiers de cet ordinateur, pour un bureau RDP.
    pub shares: mpsc::UnboundedReceiver<Share>,
    pub keys: mpsc::UnboundedReceiver<Zeroizing<String>>,
    pub size: watch::Receiver<Size>,
}

/// Retard d'affichage de l'interface.
#[derive(Default)]
pub struct Backlog {
    pending: AtomicUsize,
    room: Notify,
}

impl Backlog {
    pub fn acknowledge(&self, bytes: usize) {
        let _ = self
            .pending
            .try_update(Ordering::AcqRel, Ordering::Acquire, |pending| Some(pending.saturating_sub(bytes)));
        self.room.notify_one();
    }

    /// Envoie à l'écran, puis attend s'il a trop de retard. `false` si plus personne n'écoute.
    pub async fn show(&self, sink: &dyn Sink, bytes: Vec<u8>) -> bool {
        // Compté avant l'envoi : un accord reçu plus tôt serait perdu, et la lecture l'attendrait sans fin.
        self.pending.fetch_add(bytes.len(), Ordering::AcqRel);
        if !sink.output(bytes) {
            return false;
        }
        self.room().await;
        true
    }

    async fn room(&self) {
        if self.pending.load(Ordering::Acquire) < HIGH_WATER {
            return;
        }
        while self.pending.load(Ordering::Acquire) > LOW_WATER {
            self.room.notified().await;
        }
    }
}

/// Vers l'écran, en UTF-8 et au rythme de l'affichage.
pub struct Display<'a> {
    decoder: Decoder,
    backlog: &'a Backlog,
    sink: &'a dyn Sink,
    watcher: Watcher,
    prompts: &'a Prompts,
}

impl<'a> Display<'a> {
    pub fn new(encoding: Encoding, backlog: &'a Backlog, sink: &'a dyn Sink, prompts: &'a Prompts) -> Self {
        let decoder = charset(encoding).new_decoder();
        Self { decoder, backlog, sink, watcher: Watcher::default(), prompts }
    }

    /// `false` si plus personne n'écoute.
    pub async fn show(&mut self, bytes: Vec<u8>) -> bool {
        let bytes = decode(&mut self.decoder, bytes);
        if self.watcher.follow(&bytes, self.prompts) {
            self.sink.event(SessionEvent::PasswordPrompt { prompt: None });
        }
        self.backlog.show(self.sink, bytes).await
    }

    /// Annonce la question que le serveur laisse en attente, s'il y en a une. Sinon, ne finit jamais.
    pub async fn question(&mut self) {
        if !self.watcher.waiting() {
            return std::future::pending().await;
        }
        sleep(QUESTION_QUIET).await;
        let prompt = self.watcher.announce(self.prompts);
        self.sink.event(SessionEvent::PasswordPrompt { prompt });
    }

    /// Prochain message du serveur. Annonce entre-temps la question qu'il laisse en attente.
    async fn next(&mut self, output: &mut ChannelReadHalf) -> Option<ChannelMsg> {
        loop {
            tokio::select! {
                biased;
                message = output.wait() => return message,
                () = self.question() => {}
            }
        }
    }
}

pub enum End {
    /// Le programme distant s'est terminé, avec son code s'il est connu.
    Exited(Option<u32>),
    Lost,
}

pub fn charset(encoding: Encoding) -> &'static encoding_rs::Encoding {
    match encoding {
        Encoding::Utf8 => encoding_rs::UTF_8,
        // Windows-1252 contient ISO 8859-1 et remplace ses caractères de contrôle inutilisés.
        Encoding::Latin1 | Encoding::Windows1252 => encoding_rs::WINDOWS_1252,
        Encoding::Latin9 => encoding_rs::ISO_8859_15,
    }
}

/// Ce que la connexion demande à son terminal.
pub struct Options<'a> {
    pub encoding: Encoding,
    pub startup_command: Option<&'a str>,
    /// Shell à mettre en couleurs, s'il est connu et si le réglage le permet.
    pub colors: Option<Shell>,
    pub prompts: &'a Prompts,
}

pub async fn run(
    channel: Channel<client::Msg>,
    options: Options<'_>,
    mut input: Input,
    backlog: &Backlog,
    sink: &dyn Sink,
    opened: impl FnOnce(),
) -> Result<End, AppError> {
    let refused = |error: &russh::Error| {
        AppError::new(ErrorCode::SshProtocol, "Le serveur a refusé d'ouvrir un terminal.").detail(kind(error))
    };
    let size = *input.size.borrow_and_update();
    channel
        .request_pty(true, "xterm-256color", size.columns.into(), size.rows.into(), 0, 0, &[])
        .await
        .map_err(|e| refused(&e))?;
    channel.request_shell(true).await.map_err(|e| refused(&e))?;
    let (mut output, writer) = channel.split();
    let mut early = accepted(&mut output).await?;
    opened();

    let charset = charset(options.encoding);
    let startup = options.startup_command.map(|command| format!("{command}\n"));
    let mut display = Display::new(options.encoding, backlog, sink, options.prompts);
    let mut next = None;
    if let Some(shell) = options.colors {
        (early, next) = color(&mut output, &writer, &mut input, early, shell, &mut display).await;
    }
    let pace = &Pace::default();
    let write = async move {
        let mut encoder = charset.new_encoder();
        let mut watching = true;
        if let Some(command) = startup {
            writer.data_bytes(encode(&mut encoder, &command)).await?;
        }
        loop {
            tokio::select! {
                keys = input.keys.recv() => match keys {
                    Some(keys) => {
                        pace.asked();
                        writer.data_bytes(encode(&mut encoder, &keys)).await?;
                    }
                    None => return Ok::<_, russh::Error>(()),
                },
                changed = input.size.changed(), if watching => {
                    if changed.is_err() {
                        watching = false;
                        continue;
                    }
                    let size = *input.size.borrow_and_update();
                    writer.window_change(size.columns.into(), size.rows.into(), 0, 0).await?;
                }
            }
        }
    };
    let read = read(output, early, next, display, pace);
    tokio::pin!(write, read);
    // La lecture décide de la fin : une écriture en échec annonce une coupure qu'elle verra aussi.
    tokio::select! {
        end = &mut read => Ok(end),
        _ = &mut write => Ok(read.await),
    }
}

/// Attend l'accord pour le terminal puis pour le shell. Rend la sortie déjà arrivée.
async fn accepted(output: &mut ChannelReadHalf) -> Result<Vec<u8>, AppError> {
    let mut early = Vec::new();
    let mut granted = 0;
    while granted < 2 {
        match output.wait().await {
            Some(ChannelMsg::Success) => granted += 1,
            Some(ChannelMsg::Data { data }) => early.extend_from_slice(&data),
            Some(ChannelMsg::Failure) | None => {
                return Err(AppError::new(
                    ErrorCode::SshProtocol,
                    "Le serveur n'autorise pas les terminaux.",
                )
                .action("Ce compte est peut-être réservé au transfert de fichiers."));
            }
            Some(_) => {}
        }
    }
    Ok(early)
}

/// Attend l'invite, tape les réglages et cache leur écho. Une touche de l'utilisateur, une invite
/// méconnaissable ou un serveur lent y mettent fin : la session continue alors sans couleurs.
/// Rend la sortie qui reste à afficher et le message, autre que du texte, qui a arrêté l'attente.
async fn color(
    output: &mut ChannelReadHalf,
    writer: &ChannelWriteHalf<client::Msg>,
    input: &mut Input,
    early: Vec<u8>,
    shell: Shell,
    display: &mut Display<'_>,
) -> (Vec<u8>, Option<ChannelMsg>) {
    let limit = Instant::now() + PROMPT_LIMIT;
    let mut seen = early.clone();
    display.show(early).await;
    loop {
        tokio::select! {
            message = output.wait() => match message {
                Some(ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. }) => {
                    seen.extend_from_slice(&data);
                    // Seule la dernière ligne compte.
                    seen.drain(..seen.len().saturating_sub(4096));
                    display.show(data.to_vec()).await;
                }
                other => return (Vec::new(), other),
            },
            () = std::future::poll_fn(|_| if input.keys.is_empty() { Poll::Pending } else { Poll::Ready(()) }) => {
                return (Vec::new(), None);
            }
            () = sleep(PROMPT_QUIET), if at_prompt(&seen) => break,
            () = sleep_until(limit) => return (Vec::new(), None),
        }
    }

    if writer.data_bytes(shell.setup().into_bytes()).await.is_err() {
        return (Vec::new(), None);
    }
    let limit = Instant::now() + SETUP_LIMIT;
    let mut hidden = Vec::new();
    loop {
        let message = tokio::select! {
            message = output.wait() => message,
            () = sleep_until(limit) => {
                tracing::debug!("couleurs du shell : pas de réponse");
                return (hidden, None);
            }
        };
        match message {
            Some(ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. }) => {
                hidden.extend_from_slice(&data);
                if let Some(at) = hidden.windows(DONE.len()).position(|part| part == DONE) {
                    // La nouvelle invite prend la place de l'ancienne.
                    let mut rest = b"\r\x1b[K".to_vec();
                    rest.extend_from_slice(&hidden[at + DONE.len()..]);
                    return (rest, None);
                }
            }
            other => return (hidden, other),
        }
    }
}

async fn read(
    mut output: ChannelReadHalf,
    early: Vec<u8>,
    mut next: Option<ChannelMsg>,
    mut display: Display<'_>,
    pace: &Pace,
) -> End {
    let mut status = None;
    let mut finished = false;
    let mut batch = early;
    loop {
        if !batch.is_empty() && !display.show(std::mem::take(&mut batch)).await {
            return End::Exited(None);
        }
        let message = match next.take() {
            Some(message) => Some(message),
            None => display.next(&mut output).await,
        };
        match message {
            Some(ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. }) => {
                pace.answered();
                batch.extend_from_slice(&data);
                // Regroupe ce qui est déjà arrivé, sans attendre la suite.
                while batch.len() < BATCH {
                    let ready = tokio::select! {
                        biased;
                        message = output.wait() => message,
                        () = std::future::ready(()) => break,
                    };
                    match ready {
                        Some(ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. }) => {
                            batch.extend_from_slice(&data);
                        }
                        other => {
                            next = other;
                            break;
                        }
                    }
                }
            }
            Some(ChannelMsg::ExitStatus { exit_status }) => {
                status = Some(exit_status);
                finished = true;
            }
            Some(ChannelMsg::ExitSignal { .. } | ChannelMsg::Close) => finished = true,
            Some(_) => {}
            None if finished => return End::Exited(status),
            None => return End::Lost,
        }
    }
}

/// Le terminal de l'interface ne lit que de l'UTF-8. Une lettre coupée entre deux paquets est gardée.
fn decode(decoder: &mut Decoder, bytes: Vec<u8>) -> Vec<u8> {
    if decoder.encoding() == encoding_rs::UTF_8 {
        return bytes;
    }
    let mut text =
        String::with_capacity(decoder.max_utf8_buffer_length(bytes.len()).unwrap_or(bytes.len() * 3));
    let _ = decoder.decode_to_string(&bytes, &mut text, false);
    text.into_bytes()
}

/// Un caractère absent de l'encodage du serveur devient « ? ».
pub fn encode(encoder: &mut Encoder, text: &str) -> Vec<u8> {
    if encoder.encoding() == encoding_rs::UTF_8 {
        return text.as_bytes().to_vec();
    }
    text.chars()
        .flat_map(|c| {
            let mut buffer = [0; 4];
            let (bytes, _, unknown) = encoder.encoding().encode(c.encode_utf8(&mut buffer));
            if unknown { vec![b'?'] } else { bytes.into_owned() }
        })
        .collect()
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn les_encodages_anciens_sont_convertis_dans_les_deux_sens() {
        let latin9 = charset(Encoding::Latin9);
        assert_eq!(encode(&mut latin9.new_encoder(), "é€→"), [0xe9, 0xa4, b'?']);
        assert_eq!(decode(&mut latin9.new_decoder(), vec![0xe9, 0xa4]), "é€".as_bytes());
        // L'UTF-8 passe tel quel : l'interface recolle elle-même les lettres coupées.
        assert_eq!(decode(&mut charset(Encoding::Utf8).new_decoder(), vec![0xc3]), [0xc3]);
    }

    #[tokio::test]
    async fn la_lecture_attend_l_affichage() {
        struct Slow;
        impl Sink for Slow {
            fn output(&self, _: Vec<u8>) -> bool {
                true
            }
            fn event(&self, _: SessionEvent) -> bool {
                true
            }
        }
        let backlog = Backlog::default();
        backlog.show(&Slow, vec![0; HIGH_WATER - 1]).await;
        {
            let blocked = backlog.show(&Slow, vec![0]);
            tokio::pin!(blocked);
            let soon = std::time::Duration::from_millis(20);
            assert!(tokio::time::timeout(soon, &mut blocked).await.is_err());
            backlog.acknowledge(HIGH_WATER - LOW_WATER);
            assert!(tokio::time::timeout(soon, &mut blocked).await.is_ok());
        }
        backlog.acknowledge(usize::MAX);
        assert_eq!(backlog.pending.load(Ordering::Relaxed), 0);
    }

    #[tokio::test]
    async fn un_affichage_immediat_ne_fige_pas_la_lecture() {
        struct Fast(std::sync::Arc<Backlog>);
        impl Sink for Fast {
            fn output(&self, bytes: Vec<u8>) -> bool {
                self.0.acknowledge(bytes.len());
                true
            }
            fn event(&self, _: SessionEvent) -> bool {
                true
            }
        }
        let backlog = std::sync::Arc::new(Backlog::default());
        let sink = Fast(backlog.clone());
        let shown = backlog.show(&sink, vec![0; 2 * HIGH_WATER]);
        assert!(tokio::time::timeout(std::time::Duration::from_secs(1), shown).await.unwrap());
    }
}
