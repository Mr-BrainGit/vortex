//! Base SQLite locale. Ce module ne connaît ni Tauri ni l'interface.

mod certificates;
mod connections;
mod dashboard;
mod folders;
mod host_keys;
mod migrations;
mod portable;
mod routes;
mod secrets;
mod sessions;
mod settings;
mod text_enum;
mod validation;
mod workspaces;

#[cfg(test)]
pub(crate) use connections::sample;
pub use connections::{
    AuthMethod, Connection as SavedServer, ConnectionDraft, ConnectionOptions, Encoding, FlowControl, Parity,
    Protocol, SerialOptions,
};
pub use dashboard::{DashboardSummary, SessionState};
pub use folders::{Color, Environment, FolderContents, FolderDefaults, FolderDraft, FolderNode, Icon};
pub use portable::{ImportFolder, ImportItem, ImportPreview, SkippedEntry};
pub use routes::{Hop, Route};
pub use secrets::{SecretCategory, SecretEntry, SecretRow, VaultMeta, secret_name};
pub use sessions::SessionRecord;
pub use settings::{AppSettings, LogLevel, SettingsPatch};
pub use validation::{Text, host as check_host, optional as check_optional, username as check_username};
pub use workspaces::{SavedTab, Workspace};

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use rusqlite::Connection;
use serde::Serialize;
use time::{OffsetDateTime, macros::format_description};
use ts_rs::TS;

use crate::error::{AppError, AppResult, ErrorCode};

pub struct Database {
    connection: Mutex<Connection>,
}

/// Tout ce que l'interface affiche dans l'arborescence et les listes.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Library {
    pub folders: Vec<FolderNode>,
    pub connections: Vec<SavedServer>,
}

impl Database {
    pub fn library(&self) -> AppResult<Library> {
        let connection = self.lock()?;
        Ok(Library { folders: folders::all(&connection)?, connections: connections::all(&connection)? })
    }

    /// Ouvre la base, applique les migrations et clôt les sessions laissées
    /// ouvertes par un arrêt brutal.
    pub fn open(path: &Path) -> AppResult<Self> {
        if let Some(parent) = path.parent() {
            private_directory(parent)?;
        }
        let mut connection = Connection::open(path)?;
        restrict_to_owner(path, 0o600)?;
        configure(&connection)?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        migrations::run(&mut connection, Some(path))?;
        Self::finish(connection)
    }

    #[cfg(test)]
    pub fn in_memory() -> AppResult<Self> {
        let mut connection = Connection::open_in_memory()?;
        configure(&connection)?;
        migrations::run(&mut connection, None)?;
        Self::finish(connection)
    }

    fn finish(connection: Connection) -> AppResult<Self> {
        let interrupted = sessions::close_interrupted(&connection)?;
        if interrupted > 0 {
            tracing::info!(interrupted, "sessions interrompues clôturées");
        }
        Ok(Self { connection: Mutex::new(connection) })
    }

    pub(crate) fn lock(&self) -> AppResult<MutexGuard<'_, Connection>> {
        self.connection.lock().map_err(|_| {
            AppError::new(ErrorCode::Internal, "La base locale est dans un état incertain.")
                .action("Redémarrez Vortex.")
        })
    }
}

fn configure(connection: &Connection) -> AppResult<()> {
    connection.pragma_update(None, "foreign_keys", "ON")?;
    connection.pragma_update(None, "trusted_schema", "OFF")?;
    // Ce qui est supprimé est aussi effacé du fichier.
    connection.pragma_update(None, "secure_delete", "ON")?;
    connection.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(())
}

/// Crée un dossier que seul l'utilisateur peut ouvrir.
pub(crate) fn private_directory(path: &Path) -> AppResult<()> {
    std::fs::create_dir_all(path)?;
    restrict_to_owner(path, 0o700)
}

/// Fichier que seul son propriétaire peut lire. Écrit à côté puis renommé : un échec ne laisse pas un
/// contenu à moitié écrit.
pub(crate) fn private_file(path: &Path, content: &[u8]) -> AppResult<()> {
    // Nom imprévisible et fichier neuf : dans un dossier partagé, un lien posé d'avance recevrait le contenu.
    let temporary = path.with_file_name(format!(".{}.vortex", uuid::Uuid::new_v4().simple()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options.open(&temporary).and_then(|mut file| {
        std::io::Write::write_all(&mut file, content)?;
        file.sync_all()
    });
    if let Err(error) = written.and_then(|()| std::fs::rename(&temporary, path)) {
        let _ = std::fs::remove_file(&temporary);
        return Err(error.into());
    }
    Ok(())
}

#[cfg(unix)]
fn restrict_to_owner(path: &Path, mode: u32) -> AppResult<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
    Ok(())
}

/// Sous Windows, le dossier de données du profil n'est déjà lisible que par l'utilisateur.
#[cfg(not(unix))]
fn restrict_to_owner(_path: &Path, _mode: u32) -> AppResult<()> {
    Ok(())
}

/// UUIDv7 : trié par date de création, sans collision entre machines.
fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

/// Date UTC au format ISO 8601 à la milliseconde : triable comme du texte.
pub(crate) fn now() -> String {
    let format = format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z");
    OffsetDateTime::now_utc().format(&format).unwrap_or_else(|_| "1970-01-01T00:00:00.000Z".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_base_survit_a_une_reouverture() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data").join("vortex.db");
        let patch = SettingsPatch { sidebar_collapsed: Some(true), ..Default::default() };
        Database::open(&path).unwrap().update_settings(&patch).unwrap();
        assert!(Database::open(&path).unwrap().settings().unwrap().sidebar_collapsed);
    }

    #[cfg(unix)]
    #[test]
    fn la_base_n_est_lisible_que_par_son_proprietaire() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data").join("vortex.db");
        let _db = Database::open(&path).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);
    }

    #[test]
    fn les_dates_sont_triables() {
        let date = now();
        assert_eq!(date.len(), 24);
        assert!(date.ends_with('Z') && date.as_str() > "2026-01-01");
    }
}
