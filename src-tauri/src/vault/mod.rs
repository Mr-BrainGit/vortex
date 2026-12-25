//! Coffre-fort local. La clé n'existe en mémoire que déverrouillée ; la base ne contient que du chiffré.

mod archive;
mod content;
mod crypto;
mod generator;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use zeroize::Zeroizing;

pub use archive::{read as read_archive, write as write_archive};
pub use content::SecretContent;
pub use generator::{Recipe, generate};

use crate::error::{AppError, AppResult, ErrorCode};
use crate::secret::Secret;
use crate::storage::{Database, SecretCategory, SecretRow, VaultMeta, check_username, secret_name};
use crypto::{Cost, Key};

const MASTER: &str = "vortex/coffre/v1/mot-de-passe-maitre";
const RECOVERY: &str = "vortex/coffre/v1/cle-de-secours";
/// 160 bits : hors de portée d'une recherche, et encore recopiable à la main.
const RECOVERY_BYTES: usize = 20;
pub const MIN_PASSWORD: usize = 12;

/// Origine des secrets utilisés par les connexions. Le coffre local en est une ; Bitwarden ou
/// HashiCorp Vault en seraient d'autres, sans changer le reste de l'application.
pub trait SecretSource: Send + Sync {
    fn name(&self, id: &str) -> AppResult<String>;
    /// Échoue avec `VaultLocked` si l'utilisateur doit d'abord déverrouiller.
    fn read(&self, id: &str) -> AppResult<Stored>;
    /// Garde une valeur que le serveur vient d'accepter. Avec `id`, une nouvelle version s'ajoute.
    fn keep(&self, id: Option<&str>, new: Kept<'_>) -> AppResult<String>;
}

pub struct Stored {
    pub category: SecretCategory,
    pub content: SecretContent,
}

pub struct Kept<'a> {
    pub name: &'a str,
    pub category: SecretCategory,
    pub username: Option<&'a str>,
    pub value: &'a Secret,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct VaultStatus {
    pub exists: bool,
    pub unlocked: bool,
    /// Une clé de secours a été créée.
    pub recovery: bool,
}

/// Champs modifiables d'un secret. Sans `content`, son contenu ne change pas.
#[derive(Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct SecretDraft {
    pub name: String,
    pub category: SecretCategory,
    pub username: Option<String>,
    pub content: Option<SecretContent>,
}

struct Open {
    key: Key,
    /// Deux horloges : la première s'arrête pendant la veille, la seconde peut être déréglée.
    used: (Instant, SystemTime),
}

impl Open {
    fn new(key: Key) -> Self {
        Self { key, used: (Instant::now(), SystemTime::now()) }
    }

    fn idle(&self) -> Duration {
        self.used.0.elapsed().max(self.used.1.elapsed().unwrap_or_default())
    }
}

type Listener = Box<dyn Fn() + Send + Sync>;

pub struct Vault {
    database: Arc<Database>,
    open: Mutex<Option<Open>>,
    /// Une seule dérivation à la fois : chacune occupe au moins 64 Mio.
    deriving: Mutex<()>,
    changed: Listener,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn locked() -> AppError {
    AppError::new(ErrorCode::VaultLocked, "Le coffre est verrouillé.")
        .action("Déverrouillez-le, puis réessayez.")
}

fn context(secret: &str, version: &str) -> String {
    format!("vortex/coffre/v1/secret/{secret}/{version}")
}

pub fn check_password(password: &Secret) -> AppResult<()> {
    if password.expose().chars().count() < MIN_PASSWORD {
        return Err(AppError::invalid(format!(
            "Ce mot de passe est trop court : {MIN_PASSWORD} caractères au moins."
        )));
    }
    Ok(())
}

fn cost() -> AppResult<Cost> {
    if cfg!(test) { Ok(Cost { memory_kib: 64, iterations: 1, lanes: 1 }) } else { Cost::calibrated() }
}

impl Vault {
    /// `changed` est appelé quand le coffre se verrouille, se déverrouille ou change de contenu.
    pub fn new(database: Arc<Database>, changed: impl Fn() + Send + Sync + 'static) -> Self {
        Self { database, open: Mutex::default(), deriving: Mutex::default(), changed: Box::new(changed) }
    }

    pub fn status(&self) -> AppResult<VaultStatus> {
        let meta = self.database.vault_meta()?;
        Ok(VaultStatus {
            exists: meta.is_some(),
            unlocked: self.key().is_ok(),
            recovery: meta.is_some_and(|meta| meta.recovery_key.is_some()),
        })
    }

    pub fn create(&self, password: &Secret) -> AppResult<()> {
        check_password(password)?;
        if self.database.vault_meta()?.is_some() {
            return Err(AppError::invalid("Un coffre existe déjà."));
        }
        let key = Zeroizing::new(crypto::random()?);
        let meta = self.wrap(&key, password, None)?;
        self.database.create_vault(&meta)?;
        tracing::info!(iterations = meta.iterations, "coffre créé");
        self.set_open(key);
        Ok(())
    }

    pub fn unlock(&self, password: &Secret) -> AppResult<()> {
        let key = self.key_from(password, &self.meta()?)?;
        tracing::info!("coffre déverrouillé");
        self.set_open(key);
        Ok(())
    }

    pub fn lock(&self) {
        if lock(&self.open).take().is_some() {
            tracing::info!("coffre verrouillé");
            (self.changed)();
        }
    }

    /// Une action de l'utilisateur repousse le verrouillage. Sans effet s'il est déjà dû.
    pub fn touch(&self) {
        if self.key().is_ok()
            && let Some(open) = &mut *lock(&self.open)
        {
            open.used = (Instant::now(), SystemTime::now());
        }
    }

    /// À appeler régulièrement. Chaque lecture vérifie aussi le délai : au retour de veille, aucun
    /// secret ne sort avant ce passage.
    pub fn lock_if_idle(&self) {
        let _ = self.key();
    }

    pub fn change_password(&self, current: &Secret, new: &Secret) -> AppResult<()> {
        check_password(new)?;
        let meta = self.meta()?;
        let key = self.key_from(current, &meta)?;
        self.database.update_vault(&self.wrap(&key, new, meta.recovery_key)?)?;
        tracing::info!("mot de passe maître changé");
        self.set_open(key);
        Ok(())
    }

    /// Clé de secours, montrée une seule fois. Une précédente cesse de fonctionner.
    pub fn create_recovery(&self, password: &Secret) -> AppResult<Secret> {
        let mut meta = self.meta()?;
        let key = self.key_from(password, &meta)?;
        let code = Zeroizing::new(crypto::random::<RECOVERY_BYTES>()?);
        meta.recovery_key = Some(crypto::seal(&crypto::subkey(&*code, RECOVERY)?, RECOVERY, &*key)?);
        self.database.update_vault(&meta)?;
        tracing::info!("clé de secours créée");
        self.set_open(key);
        let text = Zeroizing::new(data_encoding::BASE32_NOPAD.encode(&*code));
        let mut grouped = String::with_capacity(text.len() * 5 / 4);
        for (index, letter) in text.chars().enumerate() {
            if index > 0 && index % 4 == 0 {
                grouped.push('-');
            }
            grouped.push(letter);
        }
        Ok(Secret::new(grouped))
    }

    /// Ouvre avec la clé de secours et choisit aussitôt un nouveau mot de passe maître.
    pub fn recover(&self, code: &Secret, new: &Secret) -> AppResult<()> {
        check_password(new)?;
        let wrong = || {
            AppError::new(ErrorCode::VaultPassword, "Cette clé de secours n'est pas la bonne.")
                .action("Vérifiez chaque groupe de quatre caractères.")
        };
        let meta = self.meta()?;
        let sealed = meta.recovery_key.clone().ok_or_else(wrong)?;
        // Les chiffres 0, 1 et 8 n'existent pas dans ce code : ce sont des lettres mal relues.
        let text: Zeroizing<String> = Zeroizing::new(
            code.expose()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .map(|c| match c.to_ascii_uppercase() {
                    '0' => 'O',
                    '1' => 'I',
                    '8' => 'B',
                    c => c,
                })
                .collect(),
        );
        let bytes = Zeroizing::new(data_encoding::BASE32_NOPAD.decode(text.as_bytes()).map_err(|_| wrong())?);
        let key =
            crypto::open_key(&crypto::subkey(&bytes, RECOVERY)?, RECOVERY, &sealed).ok_or_else(wrong)?;
        self.database.update_vault(&self.wrap(&key, new, meta.recovery_key)?)?;
        tracing::warn!("coffre ouvert avec la clé de secours");
        self.set_open(key);
        Ok(())
    }

    /// Échoue si le coffre est verrouillé.
    pub fn check_open(&self) -> AppResult<()> {
        self.key().map(drop)
    }

    /// Demandé avant une opération qui ferait sortir tout le coffre.
    pub fn verify(&self, password: &Secret) -> AppResult<()> {
        self.key_from(password, &self.meta()?).map(|_| ())
    }

    pub fn save(&self, id: Option<&str>, draft: SecretDraft) -> AppResult<String> {
        let key = self.key()?;
        let name = secret_name(&draft.name)?;
        let username = check_username(draft.username.as_deref())?;
        let current = id.map(|id| self.open_sealed(&key, id, None)).transpose()?;
        if let Some(id) = id
            && self.database.secret_summary(id)?.1 != draft.category
        {
            return Err(AppError::invalid("La catégorie d'un secret ne change pas après sa création."));
        }
        let content = draft.content.map(SecretContent::checked).transpose()?;
        if id.is_none() && content.is_none() {
            return Err(AppError::invalid("Le secret est vide."));
        }
        let effective = content.as_ref().or(current.as_ref());
        let public_key = match (draft.category, effective) {
            (SecretCategory::SshKey, Some(content)) => {
                crate::ssh::public_key(&content.value, content.passphrase.as_ref())?
            }
            _ => None,
        };
        // Un contenu identique n'encombre pas l'historique.
        let content = content.filter(|content| current.as_ref() != Some(content));
        let row = SecretRow {
            name: &name,
            category: draft.category,
            username: username.as_deref(),
            public_key: public_key.as_deref(),
        };
        let seal = content.map(|content| {
            move |secret: &str, version: &str| {
                let context = context(secret, version);
                crypto::seal(&crypto::subkey(&*key, &context)?, &context, &content.encode())
            }
        });
        let id = self.database.save_secret(id, &row, seal)?;
        (self.changed)();
        Ok(id)
    }

    pub fn delete(&self, id: &str) -> AppResult<()> {
        self.key()?;
        self.database.delete_secret(id)?;
        (self.changed)();
        Ok(())
    }

    /// Sans `version`, le contenu en service.
    pub fn content(&self, id: &str, version: Option<&str>) -> AppResult<SecretContent> {
        self.open_sealed(&self.key()?, id, version)
    }

    fn open_sealed(&self, key: &Key, id: &str, version: Option<&str>) -> AppResult<SecretContent> {
        let (version, sealed) = self.database.sealed(id, version)?;
        let context = context(id, &version);
        crypto::open(&crypto::subkey(&**key, &context)?, &context, &sealed)
            .and_then(|bytes| SecretContent::decode(&bytes))
            .ok_or_else(crypto::damaged)
    }

    fn meta(&self) -> AppResult<VaultMeta> {
        self.database.vault_meta()?.ok_or_else(|| {
            AppError::new(ErrorCode::VaultLocked, "Aucun coffre n'existe encore.").action("Créez-le d'abord.")
        })
    }

    fn wrap(&self, key: &Key, password: &Secret, recovery_key: Option<Vec<u8>>) -> AppResult<VaultMeta> {
        let _one = lock(&self.deriving);
        let cost = cost()?;
        let salt = crypto::random::<{ crypto::SALT }>()?;
        let master = crypto::derive(password.expose().as_bytes(), &salt, cost)?;
        Ok(VaultMeta {
            memory_kib: cost.memory_kib,
            iterations: cost.iterations,
            lanes: cost.lanes,
            salt: salt.to_vec(),
            wrapped_key: crypto::seal(&master, MASTER, &**key)?,
            recovery_key,
        })
    }

    fn key_from(&self, password: &Secret, meta: &VaultMeta) -> AppResult<Key> {
        let _one = lock(&self.deriving);
        let cost = Cost { memory_kib: meta.memory_kib, iterations: meta.iterations, lanes: meta.lanes };
        let master = crypto::derive(password.expose().as_bytes(), &meta.salt, cost)?;
        crypto::open_key(&master, MASTER, &meta.wrapped_key)
            .ok_or_else(|| AppError::new(ErrorCode::VaultPassword, "Mot de passe maître incorrect."))
    }

    fn set_open(&self, key: Key) {
        *lock(&self.open) = Some(Open::new(key));
        (self.changed)();
    }

    /// Clé en mémoire, si le délai d'inactivité n'est pas dépassé.
    fn key(&self) -> AppResult<Key> {
        let minutes = self.database.settings().map_or(10, |settings| settings.vault_lock_minutes);
        let mut open = lock(&self.open);
        let Some(current) = &*open else { return Err(locked()) };
        if current.idle() < Duration::from_secs(u64::from(minutes) * 60) {
            return Ok(current.key.clone());
        }
        *open = None;
        drop(open);
        tracing::info!("coffre verrouillé après inactivité");
        (self.changed)();
        Err(locked())
    }
}

impl SecretSource for Vault {
    fn name(&self, id: &str) -> AppResult<String> {
        Ok(self.database.secret_summary(id)?.0)
    }

    fn read(&self, id: &str) -> AppResult<Stored> {
        let (_, category) = self.database.secret_summary(id)?;
        Ok(Stored { category, content: self.content(id, None)? })
    }

    fn keep(&self, id: Option<&str>, new: Kept<'_>) -> AppResult<String> {
        let Some(id) = id else {
            return self.save(
                None,
                SecretDraft {
                    name: new.name.chars().take(120).collect(),
                    category: new.category,
                    username: new.username.map(str::to_owned),
                    content: Some(SecretContent::of(new.value.clone())),
                },
            );
        };
        let entry = self
            .database
            .secrets()?
            .into_iter()
            .find(|entry| entry.id == id)
            .ok_or_else(|| AppError::missing("Ce secret n'existe plus."))?;
        let mut content = self.content(id, None)?;
        // La clé reste la même : c'est sa phrase secrète qui vient d'être saisie.
        if entry.category == SecretCategory::SshKey {
            content.passphrase = Some(new.value.clone());
        } else {
            content.value = new.value.clone();
        }
        self.save(
            Some(id),
            SecretDraft {
                name: entry.name,
                category: entry.category,
                username: entry.username,
                content: Some(content),
            },
        )
    }
}

#[cfg(test)]
mod tests;
