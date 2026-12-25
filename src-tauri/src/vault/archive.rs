//! Export chiffré : un fichier qui s'ouvre avec son propre mot de passe, sur n'importe quelle machine.

use std::path::Path;

use data_encoding::BASE64;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use super::content::SecretContent;
use super::crypto::{self, Cost};
use super::{SecretDraft, Vault, check_password, cost, lock};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::secret::Secret;
use crate::storage::{SecretCategory, private_file};

const FORMAT: &str = "vortex-coffre";
const CONTEXT: &str = "vortex/export/v1";
const MAX_FILE: u64 = 64 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Envelope {
    format: String,
    version: u32,
    memory_kib: u32,
    iterations: u32,
    lanes: u32,
    salt: String,
    content: String,
}

#[derive(Serialize, Deserialize)]
struct Item {
    name: String,
    category: SecretCategory,
    username: Option<String>,
    content: SecretContent,
}

fn unreadable() -> AppError {
    AppError::invalid("Ce fichier n'est pas un export de coffre Vortex.")
}

/// Nombre de secrets écrits. L'historique et les liens avec les connexions n'en font pas partie.
pub fn write(vault: &Vault, path: &Path, password: &Secret) -> AppResult<u32> {
    check_password(password)?;
    let mut items = Vec::new();
    for entry in vault.database.secrets()? {
        let content = vault.content(&entry.id, None)?;
        items.push(Item { name: entry.name, category: entry.category, username: entry.username, content });
    }
    let content = Zeroizing::new(serde_json::to_vec(&items).map_err(|_| unreadable())?);
    let salt = crypto::random::<{ crypto::SALT }>()?;
    let _one = lock(&vault.deriving);
    let cost = cost()?;
    let key = crypto::derive(password.expose().as_bytes(), &salt, cost)?;
    let envelope = Envelope {
        format: FORMAT.to_owned(),
        version: 1,
        memory_kib: cost.memory_kib,
        iterations: cost.iterations,
        lanes: cost.lanes,
        salt: BASE64.encode(&salt),
        content: BASE64.encode(&crypto::seal(&key, CONTEXT, &content)?),
    };
    let text = serde_json::to_vec_pretty(&envelope).map_err(|_| unreadable())?;
    private_file(path, &text)?;
    tracing::info!(count = items.len(), "coffre exporté");
    Ok(u32::try_from(items.len()).unwrap_or(u32::MAX))
}

/// Ajoute les secrets du fichier. Ceux qui existent déjà à l'identique sont laissés de côté.
/// Rend le nombre d'ajouts.
pub fn read(vault: &Vault, path: &Path, password: &Secret) -> AppResult<u32> {
    vault.key()?;
    if std::fs::metadata(path)?.len() > MAX_FILE {
        return Err(unreadable());
    }
    let envelope: Envelope = serde_json::from_slice(&std::fs::read(path)?).map_err(|_| unreadable())?;
    if envelope.format != FORMAT {
        return Err(unreadable());
    }
    if envelope.version != 1 {
        return Err(AppError::invalid("Cet export vient d'une version plus récente de Vortex."));
    }
    let salt = BASE64.decode(envelope.salt.as_bytes()).map_err(|_| unreadable())?;
    let sealed = BASE64.decode(envelope.content.as_bytes()).map_err(|_| unreadable())?;
    let cost =
        Cost { memory_kib: envelope.memory_kib, iterations: envelope.iterations, lanes: envelope.lanes };
    let key = {
        let _one = lock(&vault.deriving);
        crypto::derive(password.expose().as_bytes(), &salt, cost)?
    };
    let content = crypto::open(&key, CONTEXT, &sealed).ok_or_else(|| {
        AppError::new(ErrorCode::VaultPassword, "Le mot de passe de ce fichier est incorrect.")
            .action("C'est celui choisi lors de l'export, pas votre mot de passe maître.")
    })?;
    let items: Vec<Item> = serde_json::from_slice(&content).map_err(|_| unreadable())?;
    let known = vault.database.secrets()?;
    let mut added = 0;
    for item in items {
        let same = known
            .iter()
            .filter(|e| (&e.name, e.category, &e.username) == (&item.name, item.category, &item.username))
            .any(|entry| vault.content(&entry.id, None).is_ok_and(|content| content == item.content));
        if same {
            continue;
        }
        let Item { name, category, username, content } = item;
        vault.save(None, SecretDraft { name, category, username, content: Some(content) })?;
        added += 1;
    }
    tracing::info!(added, "coffre importé");
    Ok(added)
}
