use tauri::State;

use crate::error::AppResult;
use crate::state::AppState;
use crate::storage::{SavedTab, Workspace};

#[tauri::command(async)]
pub fn workspaces_get(state: State<'_, AppState>) -> AppResult<Vec<Workspace>> {
    state.database()?.workspaces()
}

/// Sans `id`, l'espace est créé.
#[tauri::command(async)]
pub fn workspace_save(
    state: State<'_, AppState>,
    id: Option<String>,
    name: String,
    tabs: Vec<SavedTab>,
) -> AppResult<String> {
    state.database()?.save_workspace(id.as_deref(), &name, &tabs)
}

#[tauri::command(async)]
pub fn workspace_delete(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.database()?.delete_workspace(&id)
}
