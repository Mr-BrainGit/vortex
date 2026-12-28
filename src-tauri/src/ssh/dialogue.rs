//! Ce qu'une session dit à l'interface, ce qu'elle lui demande et ce qu'elle en reçoit.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, mpsc};
use ts_rs::TS;

use super::prompts::PasswordPrompt;
use crate::error::AppError;
use crate::network::tls::TlsCertificate;
pub use crate::secret::Secret;
use crate::storage::AuthMethod;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Step {
    Connecting,
    Authenticating,
    OpeningTerminal,
    OpeningFiles,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct InteractiveField {
    pub label: String,
    /// La réponse peut s'afficher pendant la saisie.
    pub echo: bool,
}

/// `account` vaut « utilisateur@hôte ». Les textes venant du serveur sont nettoyés et raccourcis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum Question {
    Username {
        server: String,
    },
    Method {
        account: String,
    },
    /// `stored` : nom du secret associé à la connexion, que la saisie peut remplacer.
    /// `can_save` : la réponse peut rejoindre le coffre si le serveur l'accepte.
    Password {
        account: String,
        refused: bool,
        can_save: bool,
        stored: Option<String>,
    },
    /// `key_path` : fichier de la clé, ou nom de son secret.
    Passphrase {
        key_path: String,
        refused: bool,
        can_save: bool,
        stored: Option<String>,
    },
    /// Le secret associé attend que le coffre soit déverrouillé.
    Unlock {
        account: String,
        secret: String,
    },
    Interactive {
        account: String,
        title: String,
        instructions: String,
        fields: Vec<InteractiveField>,
    },
    HostKey {
        server: String,
        address: String,
        algorithm: String,
        fingerprint: String,
    },
    /// Le système refuse ce certificat TLS. `changed` : un autre avait été accepté pour ce serveur.
    Certificate {
        server: String,
        address: String,
        problem: String,
        changed: bool,
        certificate: Box<TlsCertificate>,
    },
}

#[derive(Debug, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub enum Answer {
    Text {
        value: Secret,
        /// Garder dans le coffre, une fois acceptée par le serveur.
        #[serde(default)]
        save: bool,
    },
    /// Prendre ce secret dans le coffre. `link` l'associe à la connexion si le serveur l'accepte.
    Stored {
        secret_id: String,
        #[serde(default)]
        link: bool,
    },
    /// Le coffre vient d'être déverrouillé.
    Unlocked,
    /// Répondre à la main plutôt que déverrouiller le coffre.
    Manual,
    Fields {
        values: Vec<Secret>,
    },
    Method {
        method: AuthMethod,
        key_path: Option<String>,
    },
    /// Accord pour la clé d'hôte ou le certificat affiché, et pour lui seul.
    Trust,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Connected {
    /// Adresse réellement jointe. Absente derrière un bastion, qui seul la connaît.
    pub address: Option<String>,
    /// Vide si le protocole n'identifie personne.
    pub username: String,
    /// Clé vérifiée du serveur. Absente pour un protocole qui n'en a pas.
    pub algorithm: Option<String>,
    pub fingerprint: Option<String>,
    /// `false` : le protocole envoie tout en clair.
    pub encrypted: bool,
    /// Bastions traversés, dans l'ordre.
    pub via: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct KnownFingerprint {
    pub algorithm: String,
    pub fingerprint: String,
    /// Date de l'accord donné dans Vortex, ou `null` si la clé vient de `~/.ssh/known_hosts`.
    pub accepted_at: Option<String>,
}

/// Les deux empreintes à comparer quand la clé d'un serveur a changé.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct HostKeyAlert {
    pub server: String,
    pub address: String,
    pub known: Vec<KnownFingerprint>,
    pub algorithm: String,
    pub fingerprint: String,
    /// Une clé marquée `@revoked` ne peut pas être acceptée.
    pub revoked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Outcome {
    /// Fermée par l'utilisateur ou par le serveur, normalement.
    Closed,
    /// Jamais ouverte.
    Failed,
    /// Coupée en cours de route.
    Interrupted,
}

/// Ce que le serveur, ou un bastion placé devant lui, permet du presse-papiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ClipboardState {
    Ready,
    /// Le serveur a demandé un texte de cet ordinateur : le chemin est libre.
    Taken,
    /// Le texte de cet ordinateur est refusé.
    Refused,
    /// Le texte copié là-bas n'est pas donné.
    NotGiven,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum SessionEvent {
    Step {
        server: String,
        step: Step,
    },
    Question {
        id: u32,
        question: Question,
    },
    Connected {
        info: Connected,
    },
    /// Résultat de l'enregistrement demandé avec une réponse.
    Remembered {
        name: String,
        error: Option<AppError>,
    },
    /// Un programme distant attend un mot de passe, ou n'en attend plus.
    PasswordPrompt {
        prompt: Option<PasswordPrompt>,
    },
    /// Texte copié sur un écran distant.
    Copied {
        text: String,
        /// L'écran avait le clavier : le texte rejoint le presse-papiers sans autre geste.
        shared: bool,
    },
    Clipboard {
        state: ClipboardState,
    },
    Ended {
        outcome: Outcome,
        exit_status: Option<u32>,
        error: Option<AppError>,
        host_key: Option<HostKeyAlert>,
    },
}

/// Destination des événements et de la sortie du terminal, dans leur ordre d'émission.
/// `false` signifie que plus personne n'écoute.
pub trait Sink: Send + Sync + 'static {
    fn event(&self, event: SessionEvent) -> bool;
    fn output(&self, bytes: Vec<u8>) -> bool;
}

/// Fin d'une tentative : abandon par l'utilisateur, clé d'hôte bloquée ou erreur.
#[derive(Debug)]
pub enum Stop {
    Cancelled,
    HostKey { alert: Box<HostKeyAlert>, offered: String, host: String, port: u16 },
    Error(AppError),
}

impl From<AppError> for Stop {
    fn from(error: AppError) -> Self {
        Self::Error(error)
    }
}

pub struct Dialogue {
    sink: Arc<dyn Sink>,
    answers: Mutex<mpsc::Receiver<(u32, Answer)>>,
    next: AtomicU32,
}

impl Dialogue {
    pub fn new(sink: Arc<dyn Sink>, answers: mpsc::Receiver<(u32, Answer)>) -> Self {
        Self { sink, answers: Mutex::new(answers), next: AtomicU32::new(1) }
    }

    pub fn sink(&self) -> &Arc<dyn Sink> {
        &self.sink
    }

    pub fn step(&self, server: &str, step: Step) {
        tracing::debug!(?step, "étape de connexion");
        self.sink.event(SessionEvent::Step { server: server.to_owned(), step });
    }

    /// Une réponse à une question précédente est ignorée : elle ne doit jamais servir à une autre.
    pub async fn ask(&self, question: Question) -> Result<Answer, Stop> {
        let mut answers = self.answers.lock().await;
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        tracing::debug!(id, "question posée à l'utilisateur");
        if !self.sink.event(SessionEvent::Question { id, question }) {
            return Err(Stop::Cancelled);
        }
        loop {
            match answers.recv().await {
                Some((answered, answer)) if answered == id => return Ok(answer),
                Some(_) => {}
                None => return Err(Stop::Cancelled),
            }
        }
    }

    pub async fn ask_text(&self, question: Question) -> Result<Secret, Stop> {
        match self.ask(question).await? {
            Answer::Text { value, .. } => Ok(value),
            _ => Err(unexpected()),
        }
    }
}

pub fn unexpected() -> Stop {
    Stop::Error(AppError::invalid("Cette réponse ne correspond pas à la question posée."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_secret_ne_s_affiche_jamais() {
        let answer: Answer = serde_json::from_str(r#"{"kind":"text","value":"hunter2"}"#).unwrap();
        assert!(!format!("{answer:?}").contains("hunter2"));
        assert!(matches!(answer, Answer::Text { value, save: false } if value.expose() == "hunter2"));
    }
}
