use std::io::Write;

use tauri::{AppHandle, Window};

use super::exchange::{blocking, dialog};
use crate::error::{AppError, AppResult};

const MAX_EXPORT: usize = 64 * 1024 * 1024;

/// Enregistre le texte d'un terminal là où l'utilisateur le choisit. `false` s'il annule.
/// La sortie peut contenir des informations sensibles : seul son propriétaire peut lire le fichier.
#[tauri::command]
pub async fn terminal_export(app: AppHandle, window: Window, name: String, text: String) -> AppResult<bool> {
    if text.len() > MAX_EXPORT {
        return Err(AppError::invalid("Ce terminal contient trop de texte pour être exporté."));
    }
    let name: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || "-_.".contains(c) { c } else { '-' })
        .take(80)
        .collect();
    let builder = dialog(&app, &window, "Exporter la sortie du terminal")
        .set_file_name(format!("{name}.txt"))
        .add_filter("Texte", &["txt", "log"]);
    blocking(move || {
        let Some(path) = builder.blocking_save_file().and_then(|path| path.into_path().ok()) else {
            return Ok(false);
        };
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(path)?.write_all(text.as_bytes())?;
        Ok(true)
    })
    .await?
}
