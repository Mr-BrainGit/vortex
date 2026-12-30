//! Un écran ouvert : images du serveur vers l'interface, clavier, souris et texte copié vers le serveur.

use std::time::Duration;

use ironrdp::cliprdr::pdu::{ClipboardFormat, OwnedFormatDataResponse};
use ironrdp::cliprdr::{CliprdrClient, CliprdrSvcMessages};
use ironrdp::connector::connection_activation::{ConnectionActivationFactory, ConnectionActivationState};
use ironrdp::connector::{Sequence, Written};
use ironrdp::core::WriteBuf;
use ironrdp::graphics::image_processing::PixelFormat;
use ironrdp::pdu::Action;
use ironrdp::pdu::PduResult;
use ironrdp::pdu::input::fast_path::FastPathInputEvent;
use ironrdp::pdu::mcs::decode_send_data_indication;
use ironrdp::pdu::rdp::capability_sets::InputFlags;
use ironrdp::pdu::rdp::headers::{
    ShareControlPdu, ShareDataHeader, ShareDataPdu, ShareDataPduType, decode_share_control,
};
use ironrdp::pdu::rdp::server_error_info::{ErrorInfo, ProtocolIndependentCode};
use ironrdp::session::image::DecodedImage;
use ironrdp::session::{ActiveStage, ActiveStageBuilder, ActiveStageOutput};
use ironrdp_tokio::FramedWrite;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::{Instant, sleep_until, timeout};
use zeroize::Zeroizing;

use super::clipboard::{Note, TEXT};
use super::keys::Keys;
use super::viewer::{Gesture, Viewer};
use super::{Framed, Screen, adjusted, fits};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::ssh::dialogue::{ClipboardState, SessionEvent, Sink};
use crate::ssh::{End, Input, Pace, Share};

/// La taille n'est demandée qu'une fois la fenêtre au repos.
const SETTLE: Duration = Duration::from_millis(300);
/// Temps passé à réunir ce qui est déjà arrivé, avant de montrer l'image et de lire le clavier.
const GATHER: Duration = Duration::from_millis(8);
const WRITE_LIMIT: Duration = Duration::from_secs(30);
const REACTIVATION_LIMIT: Duration = Duration::from_secs(30);

struct Live<'a> {
    framed: Framed,
    stage: ActiveStage,
    image: DecodedImage,
    viewer: Viewer,
    keys: Keys,
    /// Texte proposé au serveur.
    offered: Option<Zeroizing<String>>,
    /// Le serveur ne l'a pas encore appris : ses échanges ne sont pas ouverts.
    unannounced: bool,
    /// Dernier texte connu du presse-papiers d'ici. Le proposer de nouveau effacerait une copie faite là-bas.
    seen: Option<Zeroizing<String>>,
    /// L'écran a le clavier, et le partage est permis.
    sharing: bool,
    /// Le texte demandé au serveur ira dans le presse-papiers d'ici.
    taking: bool,
    refused: bool,
    /// Aucune copie n'a été faite là-bas depuis la dernière annonce.
    ours: bool,
    /// Le serveur a déjà demandé un texte.
    taken: bool,
    pace: Pace,
    sink: &'a dyn Sink,
}

/// Fin de la boucle : la session est finie, ou la liaison coupée.
enum Halt {
    End(End),
    Error(AppError),
}

type Step<T = ()> = Result<T, Halt>;

fn broken(detail: impl std::fmt::Display) -> Halt {
    let error = AppError::new(ErrorCode::SshProtocol, "La session de bureau à distance s'est interrompue.")
        .action("Reconnectez-vous. Si l'erreur revient, vérifiez les réglages du serveur.")
        .detail(detail.to_string());
    Halt::Error(error)
}

fn canvas(width: u16, height: u16) -> DecodedImage {
    DecodedImage::new(PixelFormat::RgbA32, width.max(1), height.max(1))
}

impl Screen {
    pub async fn run(
        self,
        mut commands: UnboundedReceiver<Vec<u8>>,
        mut input: Input,
        sink: &dyn Sink,
    ) -> AppResult<End> {
        let Self { framed, result, mut notes, size, name, layout, _bastion, .. } = self;
        let factory = result.activation_factory.clone();
        let characters = result.input_flags.contains(InputFlags::UNICODE);
        let keys = Keys::new(characters, layout);
        let stage = ActiveStageBuilder {
            static_channels: result.static_channels,
            user_channel_id: result.user_channel_id,
            io_channel_id: result.io_channel_id,
            message_channel_id: result.message_channel_id,
            share_id: result.share_id,
            compression_type: result.compression_type,
            enable_server_pointer: result.enable_server_pointer,
            pointer_software_rendering: result.pointer_software_rendering,
        }
        .build();
        let image = canvas(size.width, size.height);
        let mut live = Live {
            framed,
            stage,
            image,
            viewer: Viewer::new(&name),
            keys,
            offered: None,
            unannounced: false,
            seen: None,
            sharing: false,
            taking: false,
            refused: false,
            ours: false,
            taken: false,
            pace: Pace::default(),
            sink,
        };
        live.viewer.default_cursor();
        let mut asked = size;
        let mut resize = Some(Instant::now() + SETTLE);
        let halt = loop {
            if let Some(bytes) = live.viewer.update(&live.image) {
                // Une seule image part à la fois : l'interface demande la suivante après l'avoir dessinée. Rien à
                // attendre ici, sinon le clavier et la souris attendraient aussi.
                if !sink.output(bytes) {
                    break Halt::End(End::Exited(None));
                }
            }
            let step = tokio::select! {
                frame = live.framed.read_pdu() => match frame {
                    Ok((action, frame)) => live.receive(action, &frame, &factory).await,
                    Err(_) => Err(Halt::End(End::Lost)),
                },
                bytes = commands.recv() => match bytes {
                    Some(bytes) => {
                        // Un texte copié avant cette touche doit pouvoir être collé par elle.
                        let mut step = Ok(());
                        while step.is_ok() && let Ok(share) = input.shares.try_recv() {
                            step = live.share(share).await;
                        }
                        match step {
                            Ok(()) => live.command(&bytes).await,
                            halt => halt,
                        }
                    }
                    None => Err(Halt::End(End::Exited(None))),
                },
                Some(text) = input.keys.recv() => live.offer(text).await,
                Some(share) = input.shares.recv() => live.share(share).await,
                Some(note) = notes.recv() => live.clipboard(note).await,
                Ok(()) = input.size.changed() => {
                    resize = Some(Instant::now() + SETTLE);
                    Ok(())
                }
                () = sleep_until(resize.unwrap_or_else(Instant::now)), if resize.is_some() => {
                    let size = *input.size.borrow_and_update();
                    let wanted = adjusted(size);
                    resize = None;
                    if fits(size) && (wanted.width, wanted.height) != (asked.width, asked.height) {
                        match live.stage.encode_resize(wanted.width.into(), wanted.height.into(), None, None) {
                            Some(Ok(frame)) => {
                                asked = wanted;
                                live.write(&frame).await
                            }
                            Some(Err(error)) => Err(broken(error.report())),
                            // Le serveur n'a pas encore ouvert ce canal, ou ne le connaît pas.
                            None => {
                                resize = Some(Instant::now() + SETTLE * 4);
                                Ok(())
                            }
                        }
                    } else {
                        Ok(())
                    }
                }
            };
            if let Err(halt) = step {
                break halt;
            }
        };
        let events = live.keys.release();
        if !matches!(halt, Halt::End(End::Lost)) {
            let _ = live.send(&events).await;
        }
        match halt {
            Halt::End(end) => Ok(end),
            Halt::Error(error) => Err(error),
        }
    }
}

impl Live<'_> {
    async fn write(&mut self, bytes: &[u8]) -> Step {
        if bytes.is_empty() {
            return Ok(());
        }
        match timeout(WRITE_LIMIT, self.framed.write_all(bytes)).await {
            Ok(Ok(())) => Ok(()),
            _ => Err(Halt::End(End::Lost)),
        }
    }

    async fn send(&mut self, events: &[FastPathInputEvent]) -> Step {
        let outputs = self.stage.process_fastpath_input(&mut self.image, events);
        for output in outputs.map_err(|error| broken(error.report()))? {
            if let ActiveStageOutput::ResponseFrame(frame) = output {
                self.write(&frame).await?;
            }
        }
        Ok(())
    }

    /// Traite ce message et ceux déjà arrivés : l'interface reçoit une image complète, et non ses morceaux.
    async fn receive(&mut self, action: Action, frame: &[u8], factory: &ConnectionActivationFactory) -> Step {
        let limit = Instant::now() + GATHER;
        self.process(action, frame, factory).await?;
        while Instant::now() < limit {
            let next = tokio::select! {
                biased;
                frame = self.framed.read_pdu() => frame,
                () = std::future::ready(()) => break,
            };
            let (action, frame) = next.map_err(|_| Halt::End(End::Lost))?;
            self.process(action, &frame, factory).await?;
        }
        Ok(())
    }

    async fn process(&mut self, action: Action, frame: &[u8], factory: &ConnectionActivationFactory) -> Step {
        let received = self.framed.last_read_at();
        let outputs = self.stage.process(&mut self.image, action, frame, received);
        self.follow(outputs.map_err(|error| broken(error.report()))?, factory).await
    }

    async fn command(&mut self, bytes: &[u8]) -> Step {
        let mut events = Vec::new();
        for gesture in self.viewer.receive(bytes).map_err(Halt::Error)? {
            if matches!(gesture, Gesture::Key { down: true, .. }) {
                self.pace.asked();
            }
            events.extend(self.keys.apply(&gesture));
        }
        self.send(&events).await
    }

    async fn follow(
        &mut self,
        outputs: Vec<ActiveStageOutput>,
        factory: &ConnectionActivationFactory,
    ) -> Step {
        for area in self.stage.take_damage_regions() {
            self.viewer.changed(&area);
        }
        for output in outputs {
            match output {
                ActiveStageOutput::ResponseFrame(frame) => self.write(&frame).await?,
                ActiveStageOutput::GraphicsUpdate(area) => {
                    self.pace.answered();
                    self.viewer.changed(&area);
                }
                ActiveStageOutput::PointerDefault => self.viewer.default_cursor(),
                ActiveStageOutput::PointerHidden => self.viewer.hide_cursor(),
                ActiveStageOutput::PointerBitmap(image) => self.viewer.cursor(image),
                ActiveStageOutput::DeactivateAll => {
                    timeout(REACTIVATION_LIMIT, self.reactivate(factory))
                        .await
                        .unwrap_or(Err(Halt::End(End::Lost)))?;
                }
                ActiveStageOutput::ServerRedirection(_) => {
                    return Err(broken("le serveur renvoie vers un autre serveur"));
                }
                ActiveStageOutput::Terminate(reason) => {
                    let info = self.stage.take_server_error_info();
                    return Err(ended(info, &reason.description()));
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Le serveur change de taille d'écran : il redonne ses réglages, puis toute l'image.
    async fn reactivate(&mut self, factory: &ConnectionActivationFactory) -> Step {
        use ConnectionActivationState::{ConnectionFinalization, Finalized};
        let mut sequence = factory.create();
        let mut buffer = WriteBuf::new();
        let mut done = false;
        loop {
            buffer.clear();
            let written = if sequence.next_pdu_hint().is_none() {
                sequence.step_no_input(&mut buffer)
            } else {
                let frame = self.framed.read_pdu().await;
                let (action, frame) = frame.map_err(|_| Halt::End(End::Lost))?;
                let received = self.framed.last_read_at();
                match place(action, &frame, factory.io_channel_id()) {
                    Place::Sequence => sequence.step(&frame, received, &mut buffer),
                    other => {
                        // L'image va être redonnée en entier : seuls comptent les réponses et l'état des canaux.
                        let outputs = self.stage.process(&mut self.image, action, &frame, received);
                        for output in outputs.unwrap_or_default() {
                            if let ActiveStageOutput::ResponseFrame(frame) = output {
                                self.write(&frame).await?;
                            }
                        }
                        done = other == Place::Last;
                        Ok(Written::Nothing)
                    }
                }
            };
            written.map_err(|error| broken(error.report()))?;
            let answer = buffer.filled().to_vec();
            self.write(&answer).await?;
            let state = sequence.connection_activation_state();
            let (size, share, flags, chunk) = match state {
                Finalized { desktop_size, share_id, input_flags, static_channel_chunk_size, .. } => {
                    (desktop_size, share_id, input_flags, static_channel_chunk_size)
                }
                ConnectionFinalization {
                    desktop_size,
                    share_id,
                    input_flags,
                    static_channel_chunk_size,
                    ..
                } if done => (desktop_size, share_id, input_flags, static_channel_chunk_size),
                _ => continue,
            };
            let (channel, user) = (factory.io_channel_id(), factory.user_channel_id());
            // Le serveur dessine le pointeur dans ses propres messages, jamais dans l'image.
            if !self.stage.reactivate(channel, user, share, true, false, chunk) {
                return Err(broken("réglages refusés après un changement de taille"));
            }
            self.keys.characters = flags.contains(InputFlags::UNICODE);
            self.image = canvas(size.width, size.height);
            self.viewer.resized();
            return Ok(());
        }
    }

    /// Texte que l'utilisateur veut coller sur le serveur.
    async fn offer(&mut self, text: Zeroizing<String>) -> Step {
        let text = Zeroizing::new(text.replace("\r\n", "\n"));
        self.seen = Some(text.clone());
        self.offered = Some(text);
        let ready = self.stage.get_svc_processor_mut::<CliprdrClient>().is_some_and(|board| board.is_ready());
        self.unannounced = !ready;
        if ready { self.list().await } else { Ok(()) }
    }

    async fn share(&mut self, share: Share) -> Step {
        self.sharing = matches!(share, Share::On(_));
        match share {
            Share::On(Some(text)) => {
                let known = self.seen.as_ref().is_some_and(|seen| **seen == text.replace("\r\n", "\n"));
                // Une annonce restée sans suite est refaite : le serveur a pu ne pas être prêt.
                if known && (self.taken || !self.ours) { Ok(()) } else { self.offer(text).await }
            }
            _ => Ok(()),
        }
    }

    fn state(&self, state: ClipboardState) {
        tracing::debug!(?state, "presse-papiers partagé");
        self.sink.event(SessionEvent::Clipboard { state });
    }

    async fn list(&mut self) -> Step {
        tracing::debug!(text = self.offered.is_some(), "presse-papiers annoncé au bureau distant");
        self.unannounced = false;
        self.ours = self.offered.is_some();
        let formats: &[ClipboardFormat] =
            if self.offered.is_some() { &[ClipboardFormat::new(TEXT)] } else { &[] };
        self.exchange(|board| board.initiate_copy(formats)).await
    }

    async fn clipboard(&mut self, note: Note) -> Step {
        match note {
            Note::ListWanted => self.list().await,
            Note::Ready => {
                self.state(ClipboardState::Ready);
                if self.unannounced { self.list().await } else { Ok(()) }
            }
            Note::Accepted => {
                if std::mem::take(&mut self.refused) {
                    self.state(ClipboardState::Ready);
                }
                Ok(())
            }
            Note::Refused => {
                self.refused = true;
                // Un refus passager ne doit pas empêcher de réessayer.
                self.seen = None;
                self.state(ClipboardState::Refused);
                Ok(())
            }
            Note::NotGiven => {
                if self.taking {
                    self.state(ClipboardState::NotGiven);
                }
                Ok(())
            }
            Note::Copy { text } => {
                tracing::debug!(text, "copie faite sur le bureau distant");
                self.ours = false;
                if !text {
                    return Ok(());
                }
                self.taking = self.sharing;
                self.exchange(|board| board.initiate_paste(TEXT)).await
            }
            Note::TextWanted(format) => {
                tracing::debug!(?format, "texte demandé par le bureau distant");
                if !std::mem::replace(&mut self.taken, true) {
                    self.state(ClipboardState::Taken);
                }
                let answer = match &self.offered {
                    Some(text) if format == TEXT => {
                        OwnedFormatDataResponse::new_unicode_string(&text.replace('\n', "\r\n"))
                    }
                    _ => OwnedFormatDataResponse::new_error(),
                };
                self.exchange(|board| board.submit_format_data(answer)).await
            }
            Note::Text(text) => {
                if self.taking {
                    self.seen = Some(Zeroizing::new(text.clone()));
                }
                self.sink.event(SessionEvent::Copied { text, shared: self.taking });
                Ok(())
            }
        }
    }

    /// Un presse-papiers qui n'est pas prêt n'empêche pas de travailler.
    async fn exchange(
        &mut self,
        ask: impl FnOnce(&mut CliprdrClient) -> PduResult<CliprdrSvcMessages<ironrdp::cliprdr::Client>>,
    ) -> Step {
        let Some(board) = self.stage.get_svc_processor_mut::<CliprdrClient>() else { return Ok(()) };
        let Ok(messages) = ask(board) else { return Ok(()) };
        let frame = self.stage.process_svc_processor_messages(messages);
        let frame = frame.map_err(|error| broken(error.report()))?;
        self.write(&frame).await
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Sequence,
    /// Hors du changement de taille : xrdp, par exemple, y glisse des images.
    Aside,
    /// Fin du changement de taille, que xrdp envoie compressée et que la suite d'IronRDP ne sait pas lire.
    Last,
}

fn place(action: Action, frame: &[u8], channel: u16) -> Place {
    if action == Action::FastPath {
        return Place::Aside;
    }
    let Ok(message) = decode_send_data_indication(frame) else { return Place::Sequence };
    if message.channel_id != channel {
        return Place::Aside;
    }
    let Ok(message) = decode_share_control(message) else { return Place::Sequence };
    let ShareControlPdu::Data(ShareDataHeader { share_data_pdu, .. }) = message.pdu else {
        return Place::Sequence;
    };
    match share_data_pdu {
        ShareDataPdu::Compressed { pdu_type: ShareDataPduType::FontMap, .. } => Place::Last,
        ShareDataPdu::Compressed { .. }
        | ShareDataPdu::Update(_)
        | ShareDataPdu::Pointer(_)
        | ShareDataPdu::PlaySound(_)
        | ShareDataPdu::SaveSessionInfo(_)
        | ShareDataPdu::SetKeyboardIndicators(_)
        | ShareDataPdu::SetKeyboardImeStatus(_) => Place::Aside,
        _ => Place::Sequence,
    }
}

fn ended(info: Option<ErrorInfo>, reason: &str) -> Halt {
    use ProtocolIndependentCode as Code;
    let Some(info) = info else { return Halt::End(End::Exited(None)) };
    let ErrorInfo::ProtocolIndependentCode(code) = info else { return broken(info.description()) };
    let (message, action) = match code {
        Code::None | Code::LogoffByUser | Code::RpcInitiatedDisconnectByuser => {
            return Halt::End(End::Exited(None));
        }
        Code::DisconnectedByOtherconnection => {
            ("Une autre connexion a pris la place de celle-ci.", "Reconnectez-vous pour la reprendre.")
        }
        Code::RpcInitiatedDisconnect | Code::RpcInitiatedLogoff => {
            ("Un administrateur a fermé cette session.", "Contactez l'administrateur du serveur.")
        }
        Code::IdleTimeout | Code::LogonTimeout => {
            ("Le serveur a fermé la session, qui a atteint sa durée limite.", "Reconnectez-vous.")
        }
        Code::ServerDeniedConnection | Code::ServerInsufficientPrivileges => (
            "Ce compte n'a pas le droit d'ouvrir une session à distance.",
            "Demandez ce droit à l'administrateur du serveur.",
        ),
        Code::ServerShutdown | Code::ServerReboot => {
            ("Le serveur s'arrête ou redémarre.", "Reconnectez-vous dans quelques minutes.")
        }
        _ => return broken(reason),
    };
    Halt::Error(AppError::new(ErrorCode::SshProtocol, message).action(action).detail(reason.to_owned()))
}
