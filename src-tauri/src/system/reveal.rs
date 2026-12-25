use std::path::Path;
use std::process::{Command, Stdio};

use crate::error::{AppError, AppResult, ErrorCode};

/// Le chemin est passé comme argument, sans interpréteur de commandes.
pub fn reveal(path: &Path) -> AppResult<()> {
    let mut command = if cfg!(target_os = "macos") {
        let mut command = Command::new("/usr/bin/open");
        command.arg("-R").arg(path);
        command
    } else if cfg!(windows) {
        let mut command = Command::new("explorer.exe");
        let mut argument = std::ffi::OsString::from("/select,");
        argument.push(path);
        command.arg(argument);
        command
    } else {
        let mut command = Command::new("xdg-open");
        command.arg(if path.is_dir() { path } else { path.parent().unwrap_or(path) });
        command
    };
    let child = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    let mut child = child.map_err(|error| {
        AppError::new(ErrorCode::Internal, "Le gestionnaire de fichiers du système ne s'ouvre pas.")
            .detail(error.kind().to_string())
    })?;
    // Attendre le processus évite d'en laisser un fantôme.
    std::thread::spawn(move || child.wait());
    Ok(())
}
