//! Format d'erreur unique : code stable, message clair, action proposée, détail technique.

use serde::Serialize;
use ts_rs::TS;

pub type AppResult<T> = Result<T, AppError>;

/// Codes stables : l'interface et la documentation s'appuient dessus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ErrorCode {
    StorageUnavailable,
    StorageTooRecent,
    StorageFailed,
    InvalidInput,
    NotFound,
    /// Serveur introuvable, injoignable ou muet.
    SshUnreachable,
    /// Clé d'hôte différente de celle qui est connue : la connexion est bloquée.
    SshHostKey,
    SshAuthentication,
    SshKeyFile,
    SshAgent,
    SshProtocol,
    /// Coupure après la connexion.
    SshInterrupted,
    /// Le coffre doit être déverrouillé, ou créé.
    VaultLocked,
    /// Mot de passe maître, clé de secours ou mot de passe d'export incorrect.
    VaultPassword,
    /// Contenu chiffré modifié ou illisible.
    VaultDamaged,
    /// Droits insuffisants, sur le serveur ou sur cette machine.
    FileDenied,
    /// Un fichier porte déjà ce nom, ou a changé depuis sa lecture.
    FileConflict,
    FileFailed,
    /// Outil réseau : hôte introuvable, muet, ou réponse inutilisable.
    NetworkFailed,
    Internal,
}

/// `detail` ne doit jamais contenir de secret, d'hôte ni de nom d'utilisateur.
#[derive(Debug, Clone, Serialize, TS, thiserror::Error)]
#[serde(rename_all = "camelCase")]
#[error("{message}")]
#[ts(export)]
pub struct AppError {
    pub code: ErrorCode,
    pub message: String,
    pub action: Option<String>,
    pub detail: Option<String>,
}

impl AppError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), action: None, detail: None }
    }

    pub fn action(mut self, action: impl Into<String>) -> Self {
        self.action = Some(action.into());
        self
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidInput, message)
    }

    pub fn missing(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::NotFound, message).action("La liste a peut-être changé. Réessayez.")
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(error: rusqlite::Error) -> Self {
        // Le texte complet de SQLite peut citer une valeur : seul le code est gardé.
        let detail = match error.sqlite_error() {
            Some(e) => format!("SQLite {:?} ({})", e.code, e.extended_code),
            None => "SQLite, erreur de lecture ou de conversion".to_owned(),
        };
        Self::new(ErrorCode::StorageFailed, "La base locale n'a pas pu être lue ou modifiée.")
            .action("Réessayez. Si l'erreur revient, redémarrez Vortex.")
            .detail(detail)
    }
}

impl From<std::io::Error> for AppError {
    fn from(error: std::io::Error) -> Self {
        Self::new(ErrorCode::StorageUnavailable, "Un fichier de Vortex est inaccessible.")
            .action("Vérifiez l'espace disque et les droits du dossier de données.")
            .detail(error.kind().to_string())
    }
}
