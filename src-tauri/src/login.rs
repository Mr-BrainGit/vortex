//! Nom d'utilisateur et mot de passe d'une étape : saisis, ou pris dans le coffre. Commun à tous les protocoles.

use crate::error::{AppError, ErrorCode};
use crate::secret::Secret;
use crate::ssh::Context;
use crate::ssh::dialogue::{Answer, Dialogue, Question, SessionEvent, Stop, unexpected};
use crate::storage::{AuthMethod, Hop, SecretCategory, check_username};
use crate::vault::{Kept, Stored};

pub struct Login<'a> {
    pub hop: &'a Hop,
    pub context: &'a Context,
    pub dialogue: &'a Dialogue,
    pub user: String,
    pub account: String,
    /// Le secret associé ne sert qu'une fois : le renvoyer après un refus épuiserait les essais.
    stored_used: bool,
    /// À retenir si le serveur accepte.
    pending: Option<Pending>,
}

/// Ce que l'utilisateur a demandé de retenir avec sa réponse.
enum Pending {
    /// Une valeur saisie, à écrire dans le coffre.
    Value { value: Secret, category: SecretCategory },
    /// Un secret du coffre, à associer à la connexion.
    Link { secret_id: String },
}

impl<'a> Login<'a> {
    /// Demande le nom d'utilisateur s'il manque.
    pub async fn new(
        hop: &'a Hop,
        address: &str,
        context: &'a Context,
        dialogue: &'a Dialogue,
    ) -> Result<Self, Stop> {
        let user = match &hop.username {
            Some(user) => user.clone(),
            None => {
                let answer = dialogue.ask_text(Question::Username { server: hop.name.clone() }).await?;
                check_username(Some(answer.expose()))?
                    .ok_or_else(|| AppError::invalid("Le nom d'utilisateur est obligatoire."))?
            }
        };
        let account = format!("{user}@{address}");
        Ok(Self { hop, context, dialogue, user, account, stored_used: false, pending: None })
    }

    /// Pour un service qui ne connaît qu'un mot de passe.
    pub fn without_user(hop: &'a Hop, address: &str, context: &'a Context, dialogue: &'a Dialogue) -> Self {
        let account = address.to_owned();
        Self { hop, context, dialogue, user: String::new(), account, stored_used: false, pending: None }
    }

    /// Secret associé à la connexion, sinon saisie ou choix de l'utilisateur.
    pub async fn password(&mut self, refused: bool) -> Result<Secret, Stop> {
        self.pending = None;
        if !refused
            && self.hop.auth == AuthMethod::Password
            && let Some(stored) = self.stored().await?
        {
            return Ok(stored.content.value);
        }
        loop {
            let question = Question::Password {
                account: self.account.clone(),
                refused,
                can_save: self.hop.id.is_some() && self.hop.auth != AuthMethod::Key,
                stored: self.stored_name(),
            };
            if let Some(value) = self.answer(question, SecretCategory::SshPassword).await? {
                return Ok(value);
            }
        }
    }

    /// `None` si le secret choisi n'a pas pu être lu : la question se pose à nouveau.
    pub async fn answer(
        &mut self,
        question: Question,
        category: SecretCategory,
    ) -> Result<Option<Secret>, Stop> {
        self.pending = None;
        match self.dialogue.ask(question).await? {
            Answer::Text { value, save } => {
                if save {
                    self.pending = Some(Pending::Value { value: value.clone(), category });
                }
                Ok(Some(value))
            }
            Answer::Stored { secret_id, link } => {
                let Some(stored) = self.open(&secret_id).await? else { return Ok(None) };
                if link {
                    self.pending = Some(Pending::Link { secret_id });
                }
                Ok(Some(stored.content.value))
            }
            _ => Err(unexpected()),
        }
    }

    pub fn stored_name(&self) -> Option<String> {
        self.context.secrets.name(self.hop.login_secret.as_deref()?).ok()
    }

    pub async fn stored(&mut self) -> Result<Option<Stored>, Stop> {
        match &self.hop.login_secret {
            Some(id) if !self.stored_used => {
                self.stored_used = true;
                self.open(id).await
            }
            _ => Ok(None),
        }
    }

    /// Attend le déverrouillage du coffre si besoin. `None` si l'utilisateur préfère répondre à la main.
    async fn open(&self, id: &str) -> Result<Option<Stored>, Stop> {
        loop {
            match self.context.secrets.read(id) {
                Ok(stored) => return Ok(Some(stored)),
                Err(error) if error.code == ErrorCode::VaultLocked => {
                    let secret = self.context.secrets.name(id)?;
                    match self
                        .dialogue
                        .ask(Question::Unlock { account: self.account.clone(), secret })
                        .await?
                    {
                        Answer::Unlocked => {}
                        Answer::Manual => return Ok(None),
                        _ => return Err(unexpected()),
                    }
                }
                Err(error) if error.code == ErrorCode::NotFound => return Ok(None),
                Err(error) => return Err(error.into()),
            }
        }
    }

    /// Le serveur a accepté : la réponse peut être retenue. Un échec est signalé sans couper la session.
    pub async fn remember(&mut self) {
        let (Some(pending), Some(connection)) = (self.pending.take(), self.hop.id.clone()) else { return };
        let user = Some(self.user.as_str()).filter(|user| !user.is_empty());
        let mut name = user.map_or_else(|| self.hop.name.clone(), |user| format!("{user}@{}", self.hop.name));
        let result = match &pending {
            Pending::Link { secret_id } => self.context.secrets.name(secret_id).map(|found| {
                name = found;
                secret_id.clone()
            }),
            Pending::Value { value, category } => {
                let existing = self.hop.login_secret.as_deref();
                if let Some(found) = self.stored_name() {
                    name = found;
                } else if *category == SecretCategory::Passphrase {
                    name = format!("Clé de {}", self.hop.name);
                }
                let new = Kept { name: &name, category: *category, username: user, value };
                self.context.secrets.keep(existing, new)
            }
        };
        let method = if self.hop.auth == AuthMethod::Key { AuthMethod::Key } else { AuthMethod::Password };
        let result =
            result.and_then(|id| self.context.database.use_secret_to_log_in(&connection, method, &id));
        if let Err(error) = &result {
            tracing::error!(code = ?error.code, "réponse non enregistrée dans le coffre");
        }
        self.dialogue.sink().event(SessionEvent::Remembered { name, error: result.err() });
    }
}
