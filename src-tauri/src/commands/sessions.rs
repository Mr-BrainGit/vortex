use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, InvokeBody, InvokeResponseBody};
use tauri::{AppHandle, Manager, State};
use ts_rs::TS;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::monitor::{self, Metrics, MonitorCommands};
use crate::plain::serial::{self, SerialPort};
use crate::sessions::{Purpose, Request};
use crate::ssh::dialogue::{Answer, SessionEvent, Sink};
use crate::ssh::{Context, Share, Size};
use crate::state::AppState;
use crate::storage::{ConnectionDraft, SessionRecord};
use crate::system::clipboard::Found;

/// Une saisie plus longue vient d'un collage : l'interface la découpe.
const MAX_INPUT: usize = 1024 * 1024;

/// Ce que le presse-papiers d'ici donne à un bureau distant.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ClipboardOffer {
    Off,
    Text,
    /// Un mot de passe ne part que par le bouton.
    Withheld,
    Nothing,
}

/// Dimensions du terminal, en caractères.
#[derive(Debug, Clone, Copy, Deserialize, TS)]
#[ts(export)]
pub struct TerminalSize {
    columns: u16,
    rows: u16,
}

impl From<TerminalSize> for Size {
    fn from(size: TerminalSize) -> Self {
        // En lettres pour un terminal, en points pour un écran distant.
        Self { columns: size.columns.clamp(2, 8192), rows: size.rows.clamp(1, 8192) }
    }
}

/// Un seul canal ordonné : les événements en JSON, la sortie du terminal en octets.
pub(super) struct ChannelSink(pub(super) Channel<InvokeResponseBody>);

impl Sink for ChannelSink {
    fn event(&self, event: SessionEvent) -> bool {
        serde_json::to_string(&event).is_ok_and(|json| self.0.send(InvokeResponseBody::Json(json)).is_ok())
    }

    fn output(&self, bytes: Vec<u8>) -> bool {
        self.0.send(InvokeResponseBody::Raw(bytes)).is_ok()
    }
}

pub(super) fn context(app: &AppHandle, state: &AppState) -> AppResult<Context> {
    let home = app.path().home_dir().map_err(|_| {
        AppError::new(ErrorCode::StorageUnavailable, "Votre dossier personnel est introuvable.")
    })?;
    Ok(Context { database: state.database()?.clone(), home, secrets: state.vault()?.clone() })
}

/// `share` : session ouverte vers le même serveur, dont la connexion est réutilisée.
#[tauri::command]
pub async fn session_open(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    connection_id: String,
    share: Option<String>,
    size: TerminalSize,
    channel: Channel<InvokeResponseBody>,
) -> AppResult<()> {
    let database = state.database()?;
    if !database.protocol(&connection_id)?.has_terminal() {
        return Err(AppError::invalid("Cette connexion n'ouvre pas de terminal.")
            .action("Ouvrez plutôt ses fichiers."));
    }
    let route = database.route(&connection_id)?;
    let purpose = Purpose::Terminal { connection_id, share };
    let request = Request { id, route, purpose, size: size.into() };
    state.sessions.open(request, context(&app, &state)?, Arc::new(ChannelSink(channel)))
}

/// Écran d'une connexion VNC ou RDP. `size` : place disponible, que RDP adopte. Les images arrivent en octets par le canal.
#[tauri::command]
pub async fn screen_open(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    connection_id: String,
    size: TerminalSize,
    channel: Channel<InvokeResponseBody>,
) -> AppResult<()> {
    let database = state.database()?;
    if !database.protocol(&connection_id)?.has_screen() {
        return Err(AppError::invalid("Cette connexion ne montre pas d'écran."));
    }
    let route = database.route(&connection_id)?;
    let purpose = Purpose::Screen { connection_id };
    let request = Request { id, route, purpose, size: size.into() };
    state.sessions.open(request, context(&app, &state)?, Arc::new(ChannelSink(channel)))
}

/// Clavier, souris et demandes d'image d'un écran distant : des octets bruts, avec la session en en-tête.
#[tauri::command]
pub fn screen_send(state: State<'_, AppState>, request: tauri::ipc::Request<'_>) -> AppResult<()> {
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err(AppError::invalid("Cette commande attend des octets."));
    };
    let id = request.headers().get("session").and_then(|id| id.to_str().ok());
    let id = id.ok_or_else(|| AppError::invalid("Cette commande attend une session."))?;
    if bytes.len() > MAX_INPUT {
        return Err(AppError::invalid("Ce texte est trop long pour être envoyé d'un coup."));
    }
    state.sessions.send(id, bytes.clone())
}

/// Un bureau RDP prend ou perd le clavier. Le presse-papiers n'est lu que dans le premier cas.
#[tauri::command(async)]
pub fn screen_clipboard(state: State<'_, AppState>, id: String, active: bool) -> AppResult<ClipboardOffer> {
    if !active || !state.database()?.settings()?.share_clipboard {
        state.sessions.share(&id, Share::Off)?;
        return Ok(ClipboardOffer::Off);
    }
    let (text, offer) = match state.clipboard.read() {
        Found::Text(text) => (Some(text), ClipboardOffer::Text),
        Found::Withheld => (None, ClipboardOffer::Withheld),
        Found::Nothing => (None, ClipboardOffer::Nothing),
    };
    tracing::debug!(?offer, "presse-papiers lu pour un bureau distant");
    state.sessions.share(&id, Share::On(text))?;
    Ok(offer)
}

/// Essaie une connexion en cours de saisie, identification comprise, sans ouvrir de terminal.
#[tauri::command]
pub async fn session_test(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    connection_id: Option<String>,
    draft: ConnectionDraft,
    channel: Channel<InvokeResponseBody>,
) -> AppResult<()> {
    let route = state.database()?.draft_route(connection_id.as_deref(), draft)?;
    let request = Request { id, route, purpose: Purpose::Test, size: Size { columns: 80, rows: 24 } };
    state.sessions.open(request, context(&app, &state)?, Arc::new(ChannelSink(channel)))
}

#[tauri::command]
pub fn session_answer(
    state: State<'_, AppState>,
    id: String,
    question: u32,
    answer: Answer,
) -> AppResult<()> {
    state.sessions.answer(&id, question, answer)
}

#[tauri::command]
pub fn session_write(state: State<'_, AppState>, id: String, data: String) -> AppResult<()> {
    if data.len() > MAX_INPUT {
        return Err(AppError::invalid("Ce texte est trop long pour être envoyé d'un coup."));
    }
    state.sessions.write(&id, data)
}

/// Même commande pour plusieurs terminaux. L'interface l'a montrée avec ses destinataires avant l'envoi.
/// Rend les sessions qui n'ont rien reçu, car fermées entre-temps.
#[tauri::command]
pub fn sessions_broadcast(
    state: State<'_, AppState>,
    ids: Vec<String>,
    command: String,
) -> AppResult<Vec<String>> {
    let command = command.trim();
    // Un retour à la ligne caché exécuterait autre chose que ce qui a été relu.
    if command.is_empty() || command.len() > 4096 || command.chars().any(char::is_control) {
        return Err(AppError::invalid("La commande doit tenir sur une seule ligne, sans caractère spécial."));
    }
    tracing::info!(count = ids.len(), "envoi groupé");
    Ok(ids.into_iter().filter(|id| state.sessions.write(id, format!("{command}\r")).is_err()).collect())
}

#[tauri::command]
pub fn session_resize(state: State<'_, AppState>, id: String, size: TerminalSize) -> AppResult<()> {
    state.sessions.resize(&id, size.into())
}

/// Signal Break d'une ligne série ou d'une session Telnet. Il interrompt le démarrage de certains équipements.
#[tauri::command]
pub fn session_break(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.sessions.interrupt(&id)
}

#[tauri::command(async)]
pub fn serial_ports() -> AppResult<Vec<SerialPort>> {
    serial::list()
}

#[tauri::command]
pub fn session_acknowledge(state: State<'_, AppState>, id: String, bytes: usize) {
    state.sessions.acknowledge(&id, bytes);
}

#[tauri::command]
pub fn session_close(state: State<'_, AppState>, id: String) {
    state.sessions.close(&id);
}

#[tauri::command]
pub fn monitor_commands() -> Vec<MonitorCommands> {
    monitor::all_commands()
}

/// Une mesure du serveur. L'interface ne la demande que si l'utilisateur a activé la supervision.
#[tauri::command]
pub async fn session_measure(state: State<'_, AppState>, id: String) -> AppResult<Metrics> {
    state.sessions.measure(&id).await
}

#[tauri::command(async)]
pub fn host_key_replace(state: State<'_, AppState>, id: String, fingerprint: String) -> AppResult<()> {
    state.sessions.replace_host_key(&id, &fingerprint, state.database()?)
}

#[tauri::command(async)]
pub fn session_history_get(state: State<'_, AppState>) -> AppResult<Vec<SessionRecord>> {
    state.database()?.session_history()
}

#[tauri::command(async)]
pub fn session_history_clear(state: State<'_, AppState>) -> AppResult<()> {
    state.database()?.clear_session_history()
}
