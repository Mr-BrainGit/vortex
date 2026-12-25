use serde::Serialize;
use tauri::State;
use ts_rs::TS;

use crate::error::AppResult;
use crate::state::AppState;
use crate::storage::AppSettings;
use crate::system::{accent, platform::Platform};

#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AppBootstrap {
    pub version: String,
    pub platform: Platform,
    /// Couleur d'accent du système, `#rrggbb`, si elle est connue.
    pub accent: Option<String>,
    pub data_dir: String,
    pub log_dir: String,
    pub settings: AppSettings,
}

#[tauri::command]
pub fn app_bootstrap(state: State<'_, AppState>) -> AppResult<AppBootstrap> {
    // Une interface qui redémarre a perdu ses terminaux : leurs sessions ne servent plus à personne.
    state.sessions.close_all();
    Ok(AppBootstrap {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        platform: Platform::current(),
        accent: accent::current(),
        data_dir: state.data_dir.display().to_string(),
        log_dir: state.logging.directory().display().to_string(),
        settings: state.database()?.settings()?,
    })
}
