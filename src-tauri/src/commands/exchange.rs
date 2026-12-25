//! Import, export et choix de fichiers. C'est Rust qui ouvre les dialogues :
//! l'interface ne peut donc jamais faire lire ou écrire un chemin de son choix.

use std::path::PathBuf;

use tauri::{AppHandle, Manager, State, Window};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder};

use crate::error::{AppError, AppResult, ErrorCode};
use crate::import;
use crate::state::AppState;
use crate::storage::{ImportFolder, ImportItem, ImportPreview};

/// Un dialogue bloque son fil d'exécution : il ne doit pas occuper ceux des autres commandes.
pub(super) async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| AppError::new(ErrorCode::Internal, "L'opération a été interrompue."))
}

pub(super) fn dialog(app: &AppHandle, window: &Window, title: &str) -> FileDialogBuilder<tauri::Wry> {
    app.dialog().file().set_parent(window).set_title(title)
}

pub(super) async fn pick(builder: FileDialogBuilder<tauri::Wry>) -> AppResult<Option<PathBuf>> {
    Ok(blocking(move || builder.blocking_pick_file()).await?.and_then(|path| path.into_path().ok()))
}

pub(super) fn home(app: &AppHandle) -> AppResult<PathBuf> {
    app.path()
        .home_dir()
        .map_err(|_| AppError::new(ErrorCode::StorageUnavailable, "Votre dossier personnel est introuvable."))
}

/// `None` si `~/.ssh/config` n'existe pas.
#[tauri::command]
pub async fn import_ssh_config(
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<Option<ImportPreview>> {
    let mut preview = import::read_user_ssh_config(&home(&app)?)?;
    if let Some(preview) = &mut preview {
        state.database()?.mark_duplicates(preview)?;
    }
    Ok(preview)
}

/// `None` si le choix du fichier est annulé.
#[tauri::command]
pub async fn import_file(
    app: AppHandle,
    window: Window,
    state: State<'_, AppState>,
) -> AppResult<Option<ImportPreview>> {
    let Some(path) = pick(dialog(&app, &window, "Importer des connexions")).await? else { return Ok(None) };
    let mut preview = import::read_file(&path, &home(&app)?)?;
    state.database()?.mark_duplicates(&mut preview)?;
    Ok(Some(preview))
}

#[tauri::command(async)]
pub fn import_apply(
    state: State<'_, AppState>,
    items: Vec<ImportItem>,
    folders: Vec<ImportFolder>,
    folder_id: Option<String>,
) -> AppResult<u32> {
    state.database()?.import(items, &folders, folder_id.as_deref())
}

/// Nombre de connexions écrites, ou `None` si l'export est annulé.
#[tauri::command]
pub async fn connections_export(
    app: AppHandle,
    window: Window,
    state: State<'_, AppState>,
) -> AppResult<Option<u32>> {
    let builder = dialog(&app, &window, "Exporter les connexions")
        .set_file_name("connexions-vortex.json")
        .add_filter("Connexions Vortex", &["json"]);
    let Some(path) = blocking(move || builder.blocking_save_file()).await?.and_then(|p| p.into_path().ok())
    else {
        return Ok(None);
    };
    let (folders, items) = state.database()?.export()?;
    let count = u32::try_from(items.len()).unwrap_or(u32::MAX);
    import::write_export(&path, folders, items)?;
    Ok(Some(count))
}

/// Retourne le chemin seul. Le contenu de la clé n'est pas lu.
#[tauri::command]
pub async fn key_file_pick(app: AppHandle, window: Window) -> AppResult<Option<String>> {
    let builder = dialog(&app, &window, "Choisir une clé privée").set_directory(home(&app)?.join(".ssh"));
    Ok(pick(builder).await?.map(|path| path.display().to_string()))
}
