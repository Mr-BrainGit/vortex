//! Lignes du coffre. Ce module ne voit que des contenus déjà chiffrés.

use rusqlite::{Connection as Sqlite, OptionalExtension, params};
use serde::Serialize;
use ts_rs::TS;

use super::validation::{self as check, Text};
use super::{AuthMethod, Database, new_id, now, text_enum::text_enum};
use crate::error::{AppError, AppResult};

/// Contenus gardés par secret, version en service comprise.
const KEPT_VERSIONS: u32 = 10;

text_enum! {
    SecretCategory {
        SshPassword = "ssh_password",
        Account = "account",
        SshKey = "ssh_key",
        Passphrase = "passphrase",
        Token = "token",
        Database = "database",
        Docker = "docker",
        Rdp = "rdp",
        Other = "other",
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultMeta {
    pub memory_kib: u32,
    pub iterations: u32,
    pub lanes: u32,
    pub salt: Vec<u8>,
    pub wrapped_key: Vec<u8>,
    pub recovery_key: Option<Vec<u8>>,
}

/// Une version, sans son contenu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SecretVersion {
    pub id: String,
    pub created_at: String,
}

/// Ce que l'interface montre d'un secret sans le déchiffrer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SecretEntry {
    pub id: String,
    pub name: String,
    pub category: SecretCategory,
    pub username: Option<String>,
    /// Pour une clé SSH, au format d'OpenSSH.
    pub public_key: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// La première est en service.
    pub versions: Vec<SecretVersion>,
}

pub struct SecretRow<'a> {
    pub name: &'a str,
    pub category: SecretCategory,
    pub username: Option<&'a str>,
    pub public_key: Option<&'a str>,
}

fn gone() -> AppError {
    AppError::missing("Ce secret n'existe plus.")
}

pub fn secret_name(name: &str) -> AppResult<String> {
    check::required(name, "Le nom", Text::Line(120))
}

impl Database {
    pub fn vault_meta(&self) -> AppResult<Option<VaultMeta>> {
        Ok(self
            .lock()?
            .query_row(
                "SELECT memory_kib, iterations, lanes, salt, wrapped_key, recovery_key FROM vault_meta",
                [],
                |row| {
                    Ok(VaultMeta {
                        memory_kib: row.get(0)?,
                        iterations: row.get(1)?,
                        lanes: row.get(2)?,
                        salt: row.get(3)?,
                        wrapped_key: row.get(4)?,
                        recovery_key: row.get(5)?,
                    })
                },
            )
            .optional()?)
    }

    /// Échoue si un coffre existe : le remplacer rendrait tous ses secrets illisibles.
    pub fn create_vault(&self, meta: &VaultMeta) -> AppResult<()> {
        self.lock()?.execute(
            "INSERT INTO vault_meta (id, memory_kib, iterations, lanes, salt, wrapped_key, recovery_key, created_at, updated_at)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            params![meta.memory_kib, meta.iterations, meta.lanes, meta.salt, meta.wrapped_key, meta.recovery_key, now()],
        )?;
        Ok(())
    }

    pub fn update_vault(&self, meta: &VaultMeta) -> AppResult<()> {
        let connection = self.lock()?;
        connection.execute(
            "UPDATE vault_meta SET memory_kib = ?1, iterations = ?2, lanes = ?3, salt = ?4, wrapped_key = ?5,
               recovery_key = ?6, updated_at = ?7",
            params![
                meta.memory_kib,
                meta.iterations,
                meta.lanes,
                meta.salt,
                meta.wrapped_key,
                meta.recovery_key,
                now()
            ],
        )?;
        // L'ancienne clé, qu'un ancien mot de passe ouvrirait encore, ne reste pas dans le journal de SQLite.
        connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(())
    }

    pub fn secrets(&self) -> AppResult<Vec<SecretEntry>> {
        let connection = self.lock()?;
        let mut versions = connection
            .prepare("SELECT id, created_at FROM secret_version WHERE secret_id = ?1 ORDER BY id DESC")?;
        let mut statement = connection.prepare(
            "SELECT id, name, category, username, public_key, created_at, updated_at FROM secret
             WHERE deleted_at IS NULL ORDER BY name COLLATE NOCASE, id",
        )?;
        let mut entries = statement
            .query_map([], |row| {
                Ok(SecretEntry {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    category: row.get(2)?,
                    username: row.get(3)?,
                    public_key: row.get(4)?,
                    created_at: row.get(5)?,
                    updated_at: row.get(6)?,
                    versions: Vec::new(),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        for entry in &mut entries {
            entry.versions = versions
                .query_map([&entry.id], |row| Ok(SecretVersion { id: row.get(0)?, created_at: row.get(1)? }))?
                .collect::<Result<_, _>>()?;
        }
        Ok(entries)
    }

    pub fn secret_summary(&self, id: &str) -> AppResult<(String, SecretCategory)> {
        self.lock()?
            .query_row(
                "SELECT name, category FROM secret WHERE id = ?1 AND deleted_at IS NULL",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or_else(gone)
    }

    /// Identifiant de la version et contenu chiffré. Sans `version`, celle en service.
    pub fn sealed(&self, id: &str, version: Option<&str>) -> AppResult<(String, Vec<u8>)> {
        self.lock()?
            .query_row(
                "SELECT v.id, v.sealed FROM secret_version v JOIN secret s ON s.id = v.secret_id
                 WHERE s.id = ?1 AND s.deleted_at IS NULL AND (?2 IS NULL OR v.id = ?2)
                 ORDER BY v.id DESC LIMIT 1",
                [Some(id), version],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or_else(gone)
    }

    /// `seal` chiffre le contenu pour l'identifiant du secret et celui de sa version.
    /// Sans `id`, le secret est créé. Sans `seal`, le contenu ne change pas.
    pub fn save_secret(
        &self,
        id: Option<&str>,
        row: &SecretRow<'_>,
        seal: Option<impl FnOnce(&str, &str) -> AppResult<Vec<u8>>>,
    ) -> AppResult<String> {
        let mut guard = self.lock()?;
        let tx = guard.transaction()?;
        let date = now();
        let id = match id {
            Some(id) => {
                let changed = tx.execute(
                    "UPDATE secret SET name = ?2, username = ?3, public_key = ?4, updated_at = ?5
                     WHERE id = ?1 AND deleted_at IS NULL",
                    params![id, row.name, row.username, row.public_key, date],
                )?;
                if changed == 0 {
                    return Err(gone());
                }
                id.to_owned()
            }
            None => {
                let id = new_id();
                tx.execute(
                    "INSERT INTO secret (id, name, category, username, public_key, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                    params![id, row.name, row.category, row.username, row.public_key, date],
                )?;
                id
            }
        };
        if let Some(seal) = seal {
            let version = new_id();
            let sealed = seal(&id, &version)?;
            tx.execute(
                "INSERT INTO secret_version (id, secret_id, sealed, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![version, id, sealed, date],
            )?;
            tx.execute(
                "DELETE FROM secret_version WHERE secret_id = ?1 AND id NOT IN
                   (SELECT id FROM secret_version WHERE secret_id = ?1 ORDER BY id DESC LIMIT ?2)",
                params![id, KEPT_VERSIONS],
            )?;
        }
        tx.commit()?;
        Ok(id)
    }

    /// Efface tous les contenus. Les connexions qui l'utilisaient redemanderont leur mot de passe.
    pub fn delete_secret(&self, id: &str) -> AppResult<()> {
        let mut guard = self.lock()?;
        let tx = guard.transaction()?;
        let changed = tx.execute(
            "UPDATE secret SET username = NULL, public_key = NULL, deleted_at = ?2
             WHERE id = ?1 AND deleted_at IS NULL",
            params![id, now()],
        )?;
        if changed == 0 {
            return Err(gone());
        }
        tx.execute("DELETE FROM secret_version WHERE secret_id = ?1", [id])?;
        tx.execute("UPDATE connection SET login_secret_id = NULL WHERE login_secret_id = ?1", [id])?;
        tx.execute("UPDATE connection SET sudo_secret_id = NULL WHERE sudo_secret_id = ?1", [id])?;
        tx.commit()?;
        Ok(())
    }

    /// La connexion s'identifiera avec ce secret, sans rien redemander.
    pub fn use_secret_to_log_in(
        &self,
        connection_id: &str,
        method: AuthMethod,
        secret: &str,
    ) -> AppResult<()> {
        let connection = self.lock()?;
        check_secret(&connection, Some(secret))?;
        connection.execute(
            "UPDATE connection SET login_secret_id = ?2, auth_method = ?3, updated_at = ?4 WHERE id = ?1",
            params![connection_id, secret, method, now()],
        )?;
        Ok(())
    }

    pub fn use_secret_for_sudo(&self, connection_id: &str, secret: &str) -> AppResult<()> {
        let connection = self.lock()?;
        check_secret(&connection, Some(secret))?;
        connection.execute(
            "UPDATE connection SET sudo_secret_id = ?2, updated_at = ?3 WHERE id = ?1",
            params![connection_id, secret, now()],
        )?;
        Ok(())
    }
}

pub(super) fn check_secret(tx: &Sqlite, id: Option<&str>) -> AppResult<()> {
    let Some(id) = id else { return Ok(()) };
    let exists: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM secret WHERE id = ?1 AND deleted_at IS NULL)",
        [id],
        |row| row.get(0),
    )?;
    if exists { Ok(()) } else { Err(gone()) }
}
