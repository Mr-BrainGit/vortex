use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};

use crate::commands::documents::Documents;
use crate::error::{AppError, AppResult};
use crate::files::local::Local;
use crate::files::transfers::Transfers;
use crate::network::runs::Runs;
use crate::sessions::Sessions;
use crate::storage::{AppSettings, Database, private_directory};
use crate::system::clipboard::SecretClipboard;
use crate::system::logging::Logging;
use crate::vault::Vault;

/// L'interface relit alors l'état du coffre.
const VAULT_EVENT: &str = "vault-changed";
/// Avancement d'un transfert.
const TRANSFER_EVENT: &str = "transfer-changed";
const IDLE_CHECK: Duration = Duration::from_secs(5);

/// Une base inaccessible n'empêche pas la fenêtre de s'ouvrir : l'erreur est
/// gardée ici, puis affichée avec l'action à mener.
pub struct AppState {
    database: Result<Arc<Database>, AppError>,
    vault: Result<Arc<Vault>, AppError>,
    pub sessions: Arc<Sessions>,
    pub local: Arc<Local>,
    pub transfers: Arc<Transfers>,
    pub runs: Runs,
    pub documents: Documents,
    pub clipboard: SecretClipboard,
    pub logging: Logging,
    pub data_dir: PathBuf,
}

impl AppState {
    pub fn start(app: &AppHandle) -> tauri::Result<Self> {
        let data_dir = app.path().app_data_dir()?;
        let log_dir = app.path().app_log_dir()?;
        let database = Database::open(&data_dir.join("vortex.db")).map(Arc::new);
        let settings = match &database {
            Ok(db) => db.settings().unwrap_or_default(),
            Err(_) => AppSettings::default(),
        };
        let private_logs = private_directory(&log_dir);
        let logging = Logging::start(&log_dir, &settings);
        if let Err(error) = private_logs {
            tracing::error!(detail = ?error.detail, "droits du dossier des journaux non restreints");
        }
        match &database {
            Ok(_) => tracing::info!(version = env!("CARGO_PKG_VERSION"), "démarrage"),
            Err(error) => tracing::error!(code = ?error.code, detail = ?error.detail, "base inaccessible"),
        }
        let vault = database.clone().map(|database| {
            let app = app.clone();
            Arc::new(Vault::new(database, move || {
                let _ = app.emit(VAULT_EVENT, ());
            }))
        });
        if let Ok(vault) = &vault {
            let vault = vault.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(IDLE_CHECK).await;
                    vault.lock_if_idle();
                }
            });
        }
        let transfers = {
            let app = app.clone();
            Transfers::new(move |state| {
                let _ = app.emit(TRANSFER_EVENT, state);
            })
        };
        Ok(Self {
            database,
            vault,
            sessions: Arc::default(),
            local: Arc::new(Local::new(data_dir.clone())),
            transfers,
            runs: Runs::default(),
            documents: Documents::default(),
            clipboard: SecretClipboard::default(),
            logging,
            data_dir,
        })
    }

    pub fn database(&self) -> AppResult<&Arc<Database>> {
        self.database.as_ref().map_err(Clone::clone)
    }

    pub fn vault(&self) -> AppResult<&Arc<Vault>> {
        self.vault.as_ref().map_err(Clone::clone)
    }
}
