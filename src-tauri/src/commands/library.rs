use tauri::State;

use crate::error::AppResult;
use crate::state::AppState;
use crate::storage::{Color, ConnectionDraft, FolderContents, FolderDraft, Library};

#[tauri::command(async)]
pub fn library_get(state: State<'_, AppState>) -> AppResult<Library> {
    state.database()?.library()
}

/// Sans `id`, la connexion est créée.
#[tauri::command(async)]
pub fn connection_save(
    state: State<'_, AppState>,
    id: Option<String>,
    draft: ConnectionDraft,
) -> AppResult<String> {
    state.database()?.save_connection(id.as_deref(), draft)
}

#[tauri::command(async)]
pub fn connection_duplicate(state: State<'_, AppState>, id: String) -> AppResult<String> {
    state.database()?.duplicate_connection(&id)
}

#[tauri::command(async)]
pub fn connections_move(
    state: State<'_, AppState>,
    ids: Vec<String>,
    folder_id: Option<String>,
) -> AppResult<()> {
    state.database()?.move_connections(&ids, folder_id.as_deref())
}

#[tauri::command(async)]
pub fn connections_favorite(state: State<'_, AppState>, ids: Vec<String>, favorite: bool) -> AppResult<()> {
    state.database()?.set_favorite(&ids, favorite)
}

/// Sans couleur, les connexions reprennent celle de leur dossier.
#[tauri::command(async)]
pub fn connections_color(
    state: State<'_, AppState>,
    ids: Vec<String>,
    color: Option<Color>,
) -> AppResult<()> {
    state.database()?.set_color(&ids, color)
}

#[tauri::command(async)]
pub fn connections_delete(state: State<'_, AppState>, ids: Vec<String>) -> AppResult<()> {
    state.database()?.delete_connections(&ids)
}

/// Sans `id`, le dossier est créé.
#[tauri::command(async)]
pub fn folder_save(state: State<'_, AppState>, id: Option<String>, draft: FolderDraft) -> AppResult<String> {
    state.database()?.save_folder(id.as_deref(), draft)
}

#[tauri::command(async)]
pub fn folder_move(
    state: State<'_, AppState>,
    id: String,
    parent_id: Option<String>,
    before_id: Option<String>,
) -> AppResult<()> {
    state.database()?.move_folder(&id, parent_id.as_deref(), before_id.as_deref())
}

#[tauri::command(async)]
pub fn folder_delete(state: State<'_, AppState>, id: String, contents: FolderContents) -> AppResult<()> {
    state.database()?.delete_folder(&id, contents)
}
