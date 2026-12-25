//! Coffre-fort. Un secret ne va vers l'interface que par `secret_reveal` et `password_generate`.

use std::sync::Arc;

use serde::Deserialize;
use tauri::{AppHandle, State, Window};
use ts_rs::TS;

use super::exchange::{blocking, dialog, pick};
use crate::error::{AppError, AppResult};
use crate::secret::Secret;
use crate::state::AppState;
use crate::storage::{SecretCategory, SecretEntry};
use crate::vault::{self, Recipe, SecretContent, SecretDraft, Vault, VaultStatus};

/// Partie d'un secret à copier.
#[derive(Debug, Clone, Copy, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SecretField {
    Value,
    Passphrase,
}

/// Dériver une clé prend une demi-seconde : ce travail a son propre fil.
pub(super) async fn derive<T: Send + 'static>(
    state: &AppState,
    work: impl FnOnce(&Vault) -> AppResult<T> + Send + 'static,
) -> AppResult<T> {
    let vault: Arc<Vault> = state.vault()?.clone();
    blocking(move || work(&vault)).await?
}

#[tauri::command(async)]
pub fn vault_status(state: State<'_, AppState>) -> AppResult<VaultStatus> {
    state.vault()?.status()
}

#[tauri::command]
pub async fn vault_create(state: State<'_, AppState>, password: Secret) -> AppResult<()> {
    derive(&state, move |vault| vault.create(&password)).await
}

#[tauri::command]
pub async fn vault_unlock(state: State<'_, AppState>, password: Secret) -> AppResult<()> {
    derive(&state, move |vault| vault.unlock(&password)).await
}

#[tauri::command]
pub async fn vault_recover(state: State<'_, AppState>, code: Secret, password: Secret) -> AppResult<()> {
    derive(&state, move |vault| vault.recover(&code, &password)).await
}

#[tauri::command(async)]
pub fn vault_lock(state: State<'_, AppState>) -> AppResult<()> {
    state.vault()?.lock();
    Ok(())
}

/// L'interface signale une action de l'utilisateur.
#[tauri::command(async)]
pub fn vault_touch(state: State<'_, AppState>) -> AppResult<()> {
    state.vault()?.touch();
    Ok(())
}

#[tauri::command]
pub async fn vault_change_password(
    state: State<'_, AppState>,
    current: Secret,
    password: Secret,
) -> AppResult<()> {
    derive(&state, move |vault| vault.change_password(&current, &password)).await
}

/// Rend la nouvelle clé de secours, montrée cette seule fois.
#[tauri::command]
pub async fn vault_recovery_create(state: State<'_, AppState>, password: Secret) -> AppResult<String> {
    let code = derive(&state, move |vault| vault.create_recovery(&password)).await?;
    Ok(code.expose().to_owned())
}

#[tauri::command(async)]
pub fn secrets_get(state: State<'_, AppState>) -> AppResult<Vec<SecretEntry>> {
    state.database()?.secrets()
}

/// Sans `id`, le secret est créé.
#[tauri::command]
pub async fn secret_save(
    state: State<'_, AppState>,
    id: Option<String>,
    draft: SecretDraft,
) -> AppResult<String> {
    // Lire une clé SSH protégée est aussi un calcul long.
    derive(&state, move |vault| vault.save(id.as_deref(), draft)).await
}

#[tauri::command(async)]
pub fn secret_delete(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.vault()?.delete(&id)
}

#[tauri::command(async)]
pub fn secret_reveal(
    state: State<'_, AppState>,
    id: String,
    version: Option<String>,
) -> AppResult<SecretContent> {
    state.vault()?.content(&id, version.as_deref())
}

/// Copie sans passer par l'interface. Rend le nombre de secondes avant l'effacement.
#[tauri::command(async)]
pub fn secret_copy(
    state: State<'_, AppState>,
    id: String,
    version: Option<String>,
    field: SecretField,
) -> AppResult<u16> {
    let content = state.vault()?.content(&id, version.as_deref())?;
    let text = match field {
        SecretField::Value => content.value,
        SecretField::Passphrase => {
            content.passphrase.ok_or_else(|| AppError::missing("Cette clé n'a pas de phrase secrète."))?
        }
    };
    copy(&state, text)
}

/// Copie un mot de passe généré ou une clé de secours, avec le même effacement.
#[tauri::command(async)]
pub fn secret_copy_text(state: State<'_, AppState>, text: Secret) -> AppResult<u16> {
    copy(&state, text)
}

fn copy(state: &AppState, text: Secret) -> AppResult<u16> {
    let seconds = state.database()?.settings()?.clipboard_seconds;
    state.clipboard.copy(text, seconds)?;
    Ok(seconds)
}

#[tauri::command(async)]
pub fn password_generate(recipe: Recipe) -> AppResult<String> {
    Ok(vault::generate(&recipe)?.expose().to_owned())
}

/// Nombre de secrets écrits, ou `None` si l'export est annulé. Le mot de passe maître est redemandé :
/// une fenêtre laissée ouverte ne suffit pas à emporter le coffre.
#[tauri::command]
pub async fn vault_export(
    app: AppHandle,
    window: Window,
    state: State<'_, AppState>,
    master: Secret,
    password: Secret,
) -> AppResult<Option<u32>> {
    vault::check_password(&password)?;
    derive(&state, move |vault| vault.verify(&master)).await?;
    let builder = dialog(&app, &window, "Exporter le coffre")
        .set_file_name("coffre-vortex.json")
        .add_filter("Coffre Vortex chiffré", &["json"]);
    derive(&state, move |vault| {
        let Some(path) = builder.blocking_save_file().and_then(|path| path.into_path().ok()) else {
            return Ok(None);
        };
        vault::write_archive(vault, &path, &password).map(Some)
    })
    .await
}

/// Nombre de secrets ajoutés, ou `None` si le choix du fichier est annulé.
#[tauri::command]
pub async fn vault_import(
    app: AppHandle,
    window: Window,
    state: State<'_, AppState>,
    password: Secret,
) -> AppResult<Option<u32>> {
    let builder = dialog(&app, &window, "Importer un coffre").add_filter("Coffre Vortex chiffré", &["json"]);
    let Some(path) = pick(builder).await? else { return Ok(None) };
    derive(&state, move |vault| vault::read_archive(vault, &path, &password)).await.map(Some)
}

/// Répond à un programme distant qui attend un mot de passe. Appelée par un clic ou un raccourci,
/// jamais seule. `remember` propose ce secret la prochaine fois.
#[tauri::command(async)]
pub fn session_send_secret(
    state: State<'_, AppState>,
    id: String,
    prompt: u32,
    secret_id: String,
    remember: bool,
) -> AppResult<()> {
    let (_, category) = state.database()?.secret_summary(&secret_id)?;
    if matches!(category, SecretCategory::SshKey | SecretCategory::Passphrase) {
        return Err(AppError::invalid("Une clé SSH ne répond pas à une demande de mot de passe."));
    }
    let password = state.vault()?.content(&secret_id, None)?.value;
    let connection = state.sessions.answer_prompt(&id, prompt, &password)?;
    if let Some(connection) = connection.filter(|_| remember) {
        state.database()?.use_secret_for_sudo(&connection, &secret_id)?;
    }
    Ok(())
}
