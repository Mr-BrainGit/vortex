use tauri::State;

use crate::error::AppResult;
use crate::state::AppState;
use crate::storage::DashboardSummary;

#[tauri::command(async)]
pub fn dashboard_get(state: State<'_, AppState>) -> AppResult<DashboardSummary> {
    state.database()?.dashboard()
}
