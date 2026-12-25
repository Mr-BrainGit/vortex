//! Fichiers texte de cette machine, ouverts dans la boîte à outils. L'interface n'enregistre que là
//! où l'utilisateur a pointé dans un dialogue du système.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::Serialize;
use tauri::{AppHandle, State, Window};
use ts_rs::TS;

use super::exchange::{blocking, dialog, pick};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::state::AppState;

const MAX_DOCUMENT: u64 = 32 * 1024 * 1024;

/// Fichiers choisis dans un dialogue depuis le démarrage.
#[derive(Default)]
pub struct Documents(Mutex<HashSet<PathBuf>>);

impl Documents {
    fn allow(&self, path: &Path) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).insert(path.to_owned());
    }

    fn check(&self, path: &Path) -> AppResult<()> {
        if self.0.lock().unwrap_or_else(PoisonError::into_inner).contains(path) {
            return Ok(());
        }
        Err(AppError::invalid("Choisissez d'abord où enregistrer ce fichier."))
    }
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Document {
    pub path: String,
    pub name: String,
    pub text: String,
    /// Fins de ligne de Windows, rétablies à l'enregistrement.
    pub crlf: bool,
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn read(path: &Path) -> AppResult<Document> {
    let name = name_of(path);
    let found = std::fs::metadata(path)?;
    if !found.is_file() {
        return Err(AppError::invalid(format!("« {name} » n'est pas un fichier.")));
    }
    if found.len() > MAX_DOCUMENT {
        return Err(AppError::invalid(format!(
            "« {name} » est trop gros pour être ouvert ici (32 Mo au plus)."
        )));
    }
    let text = String::from_utf8(std::fs::read(path)?).ok().filter(|text| !text.contains('\0'));
    let text =
        text.ok_or_else(|| AppError::invalid(format!("« {name} » n'est pas un fichier texte en UTF-8.")))?;
    // Des fins de ligne mélangées sont laissées telles quelles.
    let lines = text.matches('\n').count();
    let crlf = lines > 0 && text.matches("\r\n").count() == lines && text.matches('\r').count() == lines;
    let text = if crlf { text.replace("\r\n", "\n") } else { text };
    Ok(Document { path: path.display().to_string(), name, text, crlf })
}

/// Écrit dans le fichier même, pour garder ses droits et les liens qui mènent à lui.
fn write(path: &Path, text: &str, crlf: bool) -> AppResult<()> {
    let text = if crlf { text.replace('\n', "\r\n") } else { text.to_owned() };
    std::fs::write(path, text).map_err(|error| {
        let code = match error.kind() {
            std::io::ErrorKind::PermissionDenied => ErrorCode::FileDenied,
            _ => ErrorCode::FileFailed,
        };
        AppError::new(code, format!("« {} » n'a pas pu être enregistré.", name_of(path)))
            .action("Vérifiez vos droits et l'espace disque, ou choisissez un autre dossier.")
            .detail(error.kind().to_string())
    })
}

/// `None` si le choix est annulé.
#[tauri::command]
pub async fn document_open(
    app: AppHandle,
    window: Window,
    state: State<'_, AppState>,
) -> AppResult<Option<Document>> {
    let Some(path) = pick(dialog(&app, &window, "Ouvrir un fichier texte")).await? else { return Ok(None) };
    let chosen = path.clone();
    let document = blocking(move || read(&chosen)).await??;
    state.documents.allow(&path);
    Ok(Some(document))
}

/// Chemin enregistré, ou `None` si le choix est annulé. Sans `path`, l'emplacement est demandé.
#[tauri::command]
pub async fn document_save(
    app: AppHandle,
    window: Window,
    state: State<'_, AppState>,
    path: Option<String>,
    name: String,
    text: String,
    crlf: bool,
) -> AppResult<Option<String>> {
    let path = match path {
        Some(path) => {
            let path = PathBuf::from(path);
            state.documents.check(&path)?;
            path
        }
        None => {
            let builder = dialog(&app, &window, "Enregistrer le texte").set_file_name(name);
            let chosen = blocking(move || builder.blocking_save_file()).await?;
            let Some(path) = chosen.and_then(|path| path.into_path().ok()) else { return Ok(None) };
            state.documents.allow(&path);
            path
        }
    };
    let shown = path.display().to_string();
    blocking(move || write(&path, &text, crlf)).await??;
    Ok(Some(shown))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_document_garde_ses_fins_de_ligne() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.txt");
        std::fs::write(&path, "a\r\nb\r\n").unwrap();
        let document = read(&path).unwrap();
        assert_eq!(
            (document.text.as_str(), document.crlf, document.name.as_str()),
            ("a\nb\n", true, "notes.txt")
        );
        write(&path, "a\nc\n", true).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"a\r\nc\r\n");
        std::fs::write(&path, [0x7f, 0, 1]).unwrap();
        assert!(read(&path).is_err());
        assert!(read(dir.path()).is_err());
    }

    #[test]
    fn seul_un_fichier_choisi_dans_un_dialogue_est_modifiable() {
        let documents = Documents::default();
        assert!(documents.check(Path::new("/etc/hosts")).is_err());
        documents.allow(Path::new("/tmp/a"));
        assert!(documents.check(Path::new("/tmp/a")).is_ok());
        assert!(documents.check(Path::new("/tmp/../tmp/a")).is_err());
    }
}
