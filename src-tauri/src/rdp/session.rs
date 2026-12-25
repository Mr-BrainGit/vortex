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
use super::layout::Layout;
use super::viewer::Viewer;
use super::{Framed, Screen, adjusted, fits};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::ssh::dialogue::{SessionEvent, Sink};
use crate::ssh::{Backlog, End, Input};

/// La taille n'est demandée qu'une fois la fenêtre au repos.
const SETTLE: Duration = Duration::from_millis(300);
const WRITE_LIMIT: Duration = Duration::from_secs(30);
const REACTIVATION_LIMIT: Duration = Duration::from_secs(30);

struct Live<'a> {
    framed: Framed,
    stage: ActiveStage,
    image: DecodedImage,
    viewer: Viewer,
    keys: Keys,
    /// Texte proposé au serveur, à la demande de l'utilisateur.
    offered: Option<Zeroizing<String>>,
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
        backlog: &Backlog,
        sink: &dyn Sink,
    ) -> AppResult<End> {
        let Self { framed, result, mut notes, size, name, _bastion, .. } = self;
        let factory = result.activation_factory.clone();
        let characters = result.input_flags.contains(InputFlags::UNICODE);
        let keys = Keys::new(characters, Layout::of_system());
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
        let mut live = Live { framed, stage, image, viewer: Viewer::new(&name), keys, offered: None, sink };
        live.viewer.default_cursor();
        let mut asked = size;
        let mut resize = Some(Instant::now() + SETTLE);
        let halt = loop {
            if let Some(bytes) = live.viewer.update(&live.image) {
                let length = bytes.len();
                if !sink.output(bytes) {
                    break Halt::End(End::Exited(None));
                }
                backlog.sent(length).await;
            }
            let step = tokio::select! {
                frame = live.framed.read_pdu() => match frame {
                    Ok((action, frame)) => {
                        let received = live.framed.last_read_at();
                        match live.stage.process(&mut live.image, action, &frame, received) {
                            Ok(outputs) => live.follow(outputs, &factory).await,
                            Err(error) => Err(broken(error.report())),
                        }
                    }
                    Err(_) => Err(Halt::End(End::Lost)),
                },
                bytes = commands.recv() => match bytes {
                    Some(bytes) => live.command(&bytes).await,
                    None => Err(Halt::End(End::Exited(None))),
                },
                Some(text) = input.keys.recv() => live.offer(text).await,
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

    async fn command(&mut self, bytes: &[u8]) -> Step {
        let mut events = Vec::new();
        for gesture in self.viewer.receive(bytes).map_err(Halt::Error)? {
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
                ActiveStageOutput::GraphicsUpdate(area) => self.viewer.changed(&area),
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
        self.offered = Some(text);
        self.list().await
    }

    async fn list(&mut self) -> Step {
        let formats: &[ClipboardFormat] =
            if self.offered.is_some() { &[ClipboardFormat::new(TEXT)] } else { &[] };
        self.exchange(|board| board.initiate_copy(formats)).await
    }

    async fn clipboard(&mut self, note: Note) -> Step {
        match note {
            Note::ListWanted => self.list().await,
            Note::TextAvailable => self.exchange(|board| board.initiate_paste(TEXT)).await,
            Note::TextWanted(format) => {
                let answer = match &self.offered {
                    Some(text) if format == TEXT => OwnedFormatDataResponse::new_unicode_string(
                        &text.replace("\r\n", "\n").replace('\n', "\r\n"),
                    ),
                    _ => OwnedFormatDataResponse::new_error(),
                };
                self.exchange(|board| board.submit_format_data(answer)).await
            }
            Note::Text(text) => {
                self.sink.event(SessionEvent::Copied { text });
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
