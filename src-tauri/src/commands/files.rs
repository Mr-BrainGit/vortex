//! Explorateur de fichiers et transferts.

use std::path::PathBuf;
use std::sync::Arc;

use serde::Deserialize;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Manager, State, Window};
use ts_rs::TS;

use super::exchange::{blocking, dialog};
use super::sessions::{ChannelSink, context};
use crate::error::{AppError, AppResult};
use crate::files::local::{LocalPlace, volumes};
use crate::files::transfers::{Order, Side, TransferStart};
use crate::files::{Conflict, FolderListing, TextFile, TextVersion};
use crate::sessions::{Purpose, Request};
use crate::ssh::Size;
use crate::state::AppState;

const MAX_TEXT: usize = 8 * 1024 * 1024;

/// Ouvre l'explorateur d'un serveur. `share` : session ouverte dont la connexion est réutilisée.
#[tauri::command]
pub async fn files_open(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    connection_id: String,
    share: Option<String>,
    channel: Channel<InvokeResponseBody>,
) -> AppResult<()> {
    let database = state.database()?;
    if !database.protocol(&connection_id)?.has_files() {
        return Err(AppError::invalid("Cette connexion ne donne pas accès aux fichiers."));
    }
    let route = database.route(&connection_id)?;
    let purpose = Purpose::Files { connection_id, share };
    let request = Request { id, route, purpose, size: Size { columns: 80, rows: 24 } };
    state.sessions.open(request, context(&app, &state)?, Arc::new(ChannelSink(channel)))
}

/// Sans chemin, le dossier personnel du compte.
#[tauri::command]
pub async fn remote_list(
    state: State<'_, AppState>,
    session: String,
    path: Option<String>,
) -> AppResult<FolderListing> {
    state.sessions.files(&session).await?.list(path.as_deref()).await
}

#[tauri::command]
pub async fn remote_create(
    state: State<'_, AppState>,
    session: String,
    path: String,
    folder: bool,
) -> AppResult<()> {
    let files = state.sessions.files(&session).await?;
    if folder { files.create_folder(&path).await } else { files.create_file(&path).await }
}

#[tauri::command]
pub async fn remote_rename(
    state: State<'_, AppState>,
    session: String,
    from: String,
    to: String,
) -> AppResult<()> {
    state.sessions.files(&session).await?.rename(&from, &to).await
}

/// Suppression définitive : un serveur n'a pas de corbeille. L'interface l'a fait confirmer.
#[tauri::command]
pub async fn remote_delete(state: State<'_, AppState>, session: String, paths: Vec<String>) -> AppResult<()> {
    let files = state.sessions.files(&session).await?;
    tracing::info!(count = paths.len(), "suppression sur un serveur");
    for path in paths {
        files.delete(&path).await?;
    }
    Ok(())
}

#[tauri::command]
pub async fn remote_set_mode(
    state: State<'_, AppState>,
    session: String,
    paths: Vec<String>,
    mode: u32,
) -> AppResult<()> {
    let files = state.sessions.files(&session).await?;
    for path in paths {
        files.set_mode(&path, mode).await?;
    }
    Ok(())
}

#[tauri::command]
pub async fn remote_read_text(
    state: State<'_, AppState>,
    session: String,
    path: String,
) -> AppResult<TextFile> {
    state.sessions.files(&session).await?.read_text(&path).await
}

#[tauri::command]
pub async fn remote_write_text(
    state: State<'_, AppState>,
    session: String,
    path: String,
    text: String,
    crlf: bool,
    expected: Option<TextVersion>,
) -> AppResult<TextVersion> {
    if text.len() > MAX_TEXT {
        return Err(AppError::invalid("Ce texte est trop long pour être enregistré ici."));
    }
    state.sessions.files(&session).await?.write_text(&path, &text, crlf, expected).await
}

/// Dossiers courants et disques de cette machine. Le premier sert de point de départ.
#[tauri::command]
pub async fn local_places(app: AppHandle) -> AppResult<Vec<LocalPlace>> {
    let paths = app.path();
    let mut places: Vec<LocalPlace> = [
        ("Dossier personnel", paths.home_dir()),
        ("Bureau", paths.desktop_dir()),
        ("Documents", paths.document_dir()),
        ("Téléchargements", paths.download_dir()),
    ]
    .into_iter()
    .filter_map(|(name, path)| Some(LocalPlace { name: name.into(), path: path.ok()?.display().to_string() }))
    .collect();
    places.extend(blocking(volumes).await?);
    Ok(places)
}

#[tauri::command]
pub async fn local_list(state: State<'_, AppState>, path: String) -> AppResult<FolderListing> {
    let local = state.local.clone();
    blocking(move || local.list(&path)).await?
}

#[tauri::command]
pub async fn local_create_folder(state: State<'_, AppState>, path: String, name: String) -> AppResult<()> {
    let local = state.local.clone();
    blocking(move || local.create_folder(&path, &name)).await?
}

fn texts(paths: Vec<tauri_plugin_dialog::FilePath>) -> Vec<String> {
    let known = paths.into_iter().filter_map(|path| path.into_path().ok());
    known.map(|path: PathBuf| path.display().to_string()).collect()
}

/// Fichiers choisis dans le sélecteur du système. Vide si le choix est annulé.
#[tauri::command]
pub async fn local_pick_files(app: AppHandle, window: Window) -> AppResult<Vec<String>> {
    let builder = dialog(&app, &window, "Envoyer des fichiers");
    Ok(texts(blocking(move || builder.blocking_pick_files()).await?.unwrap_or_default()))
}

#[tauri::command]
pub async fn local_pick_folder(app: AppHandle, window: Window) -> AppResult<Option<String>> {
    let builder = dialog(&app, &window, "Télécharger dans un dossier");
    Ok(texts(blocking(move || builder.blocking_pick_folder()).await?.into_iter().collect()).pop())
}

/// Une machine : `null` pour celle-ci, sinon la session d'un serveur.
async fn side(state: &AppState, session: Option<&str>) -> AppResult<Side> {
    Ok(match session {
        None => Side::Local(state.local.clone()),
        Some(id) => Side::Remote(state.sessions.files(id).await?),
    })
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct TransferOrder {
    source: Option<String>,
    paths: Vec<String>,
    target: Option<String>,
    folder: String,
    conflict: Option<Conflict>,
}

#[tauri::command]
pub async fn transfer_start(state: State<'_, AppState>, order: TransferOrder) -> AppResult<TransferStart> {
    let TransferOrder { source, paths, target, folder, conflict } = order;
    let (source, target) = (side(&state, source.as_deref()).await?, side(&state, target.as_deref()).await?);
    state.transfers.start(Order { source, paths, target, folder, conflict }).await
}

#[tauri::command]
pub async fn transfer_retry(
    state: State<'_, AppState>,
    id: String,
    source: Option<String>,
    target: Option<String>,
) -> AppResult<()> {
    let (source, target) = (side(&state, source.as_deref()).await?, side(&state, target.as_deref()).await?);
    state.transfers.retry(&id, source, target)
}

#[tauri::command]
pub fn transfer_cancel(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.transfers.cancel(&id)
}

#[tauri::command]
pub fn transfers_forget(state: State<'_, AppState>, ids: Vec<String>) {
    state.transfers.forget(&ids);
}

/// Montre un élément dans le Finder ou l'Explorateur.
#[tauri::command]
pub async fn local_reveal(state: State<'_, AppState>, path: String) -> AppResult<()> {
    let local = state.local.clone();
    blocking(move || {
        local.exists(&path)?;
        crate::system::reveal::reveal(std::path::Path::new(&path))
    })
    .await?
}
