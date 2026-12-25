//! Clés SSH : celles du coffre et celles de `~/.ssh`.

use std::path::PathBuf;

use serde::Serialize;
use tauri::{AppHandle, State, Window};
use ts_rs::TS;

use super::exchange::{blocking, dialog, home, pick};
use super::vault::derive;
use crate::error::{AppError, AppResult};
use crate::secret::Secret;
use crate::ssh::{self, KeyInfo, KeyKind, LocalKey};
use crate::state::AppState;
use crate::storage::{SecretCategory, private_file};
use crate::vault::{SecretContent, SecretDraft};

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct VaultKey {
    /// Identifiant du secret.
    pub id: String,
    /// Absent si la clé publique est cachée par une phrase secrète inconnue de Vortex.
    pub info: Option<KeyInfo>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct KeyRing {
    pub vault: Vec<VaultKey>,
    pub local: Vec<LocalKey>,
    /// Dossier des clés de cette machine.
    pub folder: String,
}

fn folder(app: &AppHandle) -> AppResult<PathBuf> {
    Ok(home(app)?.join(".ssh"))
}

/// Lisible coffre verrouillé : rien de confidentiel n'en sort.
#[tauri::command]
pub async fn ssh_keys_get(app: AppHandle, state: State<'_, AppState>) -> AppResult<KeyRing> {
    let secrets = state.database()?.secrets()?.into_iter();
    let vault = secrets
        .filter(|entry| entry.category == SecretCategory::SshKey)
        .map(|entry| VaultKey { info: entry.public_key.as_deref().and_then(ssh::describe), id: entry.id })
        .collect();
    let folder = folder(&app)?;
    let shown = folder.display().to_string();
    let local = blocking(move || ssh::local_keys(&folder)).await?;
    Ok(KeyRing { vault, local, folder: shown })
}

fn draft(name: String, value: Secret, passphrase: Option<Secret>) -> SecretDraft {
    let content = Some(SecretContent { value, passphrase, notes: None });
    SecretDraft { name, category: SecretCategory::SshKey, username: None, content }
}

/// Crée une clé dans le coffre et rend l'identifiant de son secret. La clé privée ne passe pas par
/// l'interface.
#[tauri::command]
pub async fn ssh_key_generate(
    state: State<'_, AppState>,
    name: String,
    kind: KeyKind,
    passphrase: Option<Secret>,
) -> AppResult<String> {
    let passphrase = passphrase.filter(|text| !text.is_empty());
    derive(&state, move |vault| {
        // Une clé RSA est longue à trouver : autant savoir avant si le coffre peut la recevoir.
        vault.check_open()?;
        let name = crate::storage::secret_name(&name)?;
        let private = ssh::generate(kind, &name, passphrase.as_ref())?;
        vault.save(None, draft(name, private, passphrase))
    })
    .await
}

/// Copie une clé privée dans le coffre. `file` est un nom de fichier de `~/.ssh` ; sans lui, le
/// sélecteur du système s'ouvre. `None` si ce choix est annulé. Le fichier d'origine reste en place.
#[tauri::command]
pub async fn ssh_key_import(
    app: AppHandle,
    window: Window,
    state: State<'_, AppState>,
    file: Option<String>,
    passphrase: Option<Secret>,
) -> AppResult<Option<String>> {
    let folder = folder(&app)?;
    let path = match file {
        Some(file) => {
            // L'interface ne choisit que parmi les clés listées, jamais un chemin.
            if !ssh::local_keys(&folder).iter().any(|key| key.private && key.file == file) {
                return Err(AppError::missing("Cette clé n'est plus dans votre dossier « .ssh »."));
            }
            folder.join(file)
        }
        None => {
            let builder = dialog(&app, &window, "Importer une clé privée").set_directory(folder);
            let Some(path) = pick(builder).await? else { return Ok(None) };
            path
        }
    };
    let passphrase = passphrase.filter(|text| !text.is_empty());
    derive(&state, move |vault| {
        let name =
            path.file_name().map_or_else(|| "Clé SSH".into(), |name| name.to_string_lossy().into_owned());
        let private = ssh::read_key_file(&path)
            .ok_or_else(|| AppError::invalid(format!("« {name} » n'est pas une clé privée lisible.")))?;
        vault.save(None, draft(name, private, passphrase))
    })
    .await
    .map(Some)
}

/// Écrit la clé privée et sa clé publique dans des fichiers. `false` si le choix est annulé.
#[tauri::command]
pub async fn ssh_key_export(
    app: AppHandle,
    window: Window,
    state: State<'_, AppState>,
    id: String,
    passphrase: Option<Secret>,
) -> AppResult<bool> {
    let passphrase = passphrase.filter(|text| !text.is_empty());
    let content = state.vault()?.content(&id, None)?;
    let (name, category) = state.database()?.secret_summary(&id)?;
    if category != SecretCategory::SshKey {
        return Err(AppError::invalid("Ce secret n'est pas une clé SSH."));
    }
    let private = blocking(move || {
        let private = ssh::protect(&content.value, content.passphrase.as_ref(), passphrase.as_ref())?;
        AppResult::Ok((private, ssh::public_key(&content.value, content.passphrase.as_ref())?))
    });
    let (private, public) = private.await??;
    let safe: String =
        name.chars().map(|c| if c.is_alphanumeric() || "-_.".contains(c) { c } else { '-' }).collect();
    let builder = dialog(&app, &window, "Exporter la clé privée").set_file_name(safe.trim_start_matches('.'));
    let Some(path) =
        blocking(move || builder.blocking_save_file()).await?.and_then(|path| path.into_path().ok())
    else {
        return Ok(false);
    };
    private_file(&path, private.expose().as_bytes())?;
    if let Some(public) = public {
        let mut beside = path.into_os_string();
        beside.push(".pub");
        // Le dialogue n'a demandé d'accord que pour le premier fichier : le second ne remplace rien.
        let created = std::fs::OpenOptions::new().write(true).create_new(true).open(beside);
        if let Ok(mut file) = created {
            std::io::Write::write_all(&mut file, format!("{public} {name}\n").as_bytes())?;
        }
    }
    tracing::info!("clé SSH exportée à la demande de l'utilisateur");
    Ok(true)
}

/// Autorise une clé publique sur le serveur d'une session ouverte. `false` si elle l'était déjà.
#[tauri::command]
pub async fn ssh_key_install(
    state: State<'_, AppState>,
    session: String,
    public_key: String,
    comment: String,
) -> AppResult<bool> {
    let public_key = public_key.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
    if ssh::describe(&public_key).is_none() {
        return Err(AppError::invalid("Cette clé publique est illisible."));
    }
    let comment: String = comment.chars().filter(|c| !c.is_control()).take(120).collect();
    let line = format!("{public_key} {comment}");
    state.sessions.files(&session).await?.authorize(line.trim()).await
}
