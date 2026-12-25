use tauri::State;

use crate::error::AppResult;
use crate::state::AppState;
use crate::storage::{AppSettings, SettingsPatch};

#[tauri::command(async)]
pub fn settings_update(state: State<'_, AppState>, patch: SettingsPatch) -> AppResult<AppSettings> {
    let settings = state.database()?.update_settings(&patch)?;
    if patch.log_level.is_some() {
        state.logging.set_level(settings.log_level);
    }
    Ok(settings)
}
