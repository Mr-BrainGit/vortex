//! Identification. Le serveur dit ce qu'il accepte, la connexion dit quoi proposer,
//! et tout secret est demandé au moment de servir.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use russh::client::{AuthResult, Handle, KeyboardInteractiveAuthResponse as Reply};
use russh::keys::agent::AgentIdentity;
use russh::keys::{self, HashAlg, PrivateKey, PrivateKeyWithHashAlg};
use russh::{MethodKind, MethodSet};
use tokio::time::timeout;
use zeroize::Zeroizing;

use super::agent;
use super::dialogue::{
    Answer, Dialogue, InteractiveField, Question, Secret, SessionEvent, Step, Stop, unexpected,
};
use super::link::{Client, Context, address_of, kind};
use super::prompts::asks_password;
use crate::error::{AppError, ErrorCode};
use crate::storage::{AuthMethod, Hop, SecretCategory, Text, check_optional, check_username};
use crate::vault::{Kept, Stored};

/// Noms essayés par OpenSSH quand aucune clé n'est indiquée.
const DEFAULT_KEYS: [&str; 3] = ["id_ed25519", "id_ecdsa", "id_rsa"];
/// La plupart des serveurs coupent après six essais.
const MAX_AGENT_KEYS: usize = 5;
/// Un serveur ne doit pas pouvoir remplir l'écran.
const MAX_SERVER_TEXT: usize = 1000;
const MAX_FIELDS: usize = 10;
/// Assez long pour une validation sur téléphone, que certains serveurs attendent avant de répondre.
const REPLY_LIMIT: Duration = Duration::from_secs(90);

enum Progress {
    Done,
    /// Étape acceptée, mais le serveur en demande une autre.
    More(MethodSet),
    Refused(MethodSet),
}

impl From<AuthResult> for Progress {
    fn from(result: AuthResult) -> Self {
        match result {
            AuthResult::Success => Self::Done,
            AuthResult::Failure { remaining_methods, partial_success: true } => Self::More(remaining_methods),
            AuthResult::Failure { remaining_methods, .. } => Self::Refused(remaining_methods),
        }
    }
}

struct Attempt<'a> {
    handle: Handle<Client>,
    hop: &'a Hop,
    context: &'a Context,
    dialogue: &'a Dialogue,
    user: String,
    account: String,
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

/// Rend la connexion identifiée et le nom d'utilisateur retenu.
pub async fn authenticate(
    handle: Handle<Client>,
    hop: &Hop,
    context: &Context,
    dialogue: &Dialogue,
) -> Result<(Handle<Client>, String), Stop> {
    let user = match &hop.username {
        Some(user) => user.clone(),
        None => {
            let answer = dialogue.ask_text(Question::Username { server: hop.name.clone() }).await?;
            check_username(Some(answer.expose()))?
                .ok_or_else(|| AppError::invalid("Le nom d'utilisateur est obligatoire."))?
        }
    };
    let account = format!("{user}@{}", address_of(hop));
    dialogue.step(&hop.name, Step::Authenticating);
    let mut attempt =
        Attempt { handle, hop, context, dialogue, user, account, stored_used: false, pending: None };
    attempt.run().await?;
    attempt.remember().await;
    Ok((attempt.handle, attempt.user))
}

impl Attempt<'_> {
    async fn run(&mut self) -> Result<(), Stop> {
        let user = self.user.clone();
        // Sans secret : le serveur répond par la liste de ce qu'il accepte.
        let mut accepted = match reply(&self.hop.name, self.handle.authenticate_none(user)).await?.into() {
            Progress::Done => return Ok(()),
            Progress::More(methods) | Progress::Refused(methods) => methods,
        };
        let (method, key_path) = match self.hop.auth {
            AuthMethod::Ask => {
                match self.dialogue.ask(Question::Method { account: self.account.clone() }).await? {
                    Answer::Method { method, key_path } if method != AuthMethod::Ask => (
                        method,
                        check_optional(key_path.as_deref(), "Le chemin de la clé", Text::Line(1024))?,
                    ),
                    _ => return Err(unexpected()),
                }
            }
            method => (method, self.hop.key_path.clone()),
        };
        let mut progress = match method {
            AuthMethod::Key => self.key(&accepted, key_path.as_deref()).await?,
            AuthMethod::Agent => self.agent(&accepted).await?,
            AuthMethod::Password | AuthMethod::Ask => self.typed(&accepted).await?,
        };
        // Double authentification : la suite se saisit toujours.
        loop {
            match progress {
                Progress::Done => return Ok(()),
                Progress::More(methods) => accepted = methods,
                Progress::Refused(methods) => return Err(self.refused(&methods, "Le serveur a refusé.")),
            }
            progress = self.typed(&accepted).await?;
        }
    }

    /// Mot de passe, ou questions posées par le serveur. Redemandé tant qu'il l'accepte.
    async fn typed(&mut self, accepted: &MethodSet) -> Result<Progress, Stop> {
        let mut accepted = accepted.clone();
        let mut refused = false;
        loop {
            let progress = if accepted.contains(&MethodKind::Password) {
                let password = self.password(refused).await?;
                reply(
                    &self.hop.name,
                    self.handle.authenticate_password(self.user.as_str(), password.expose()),
                )
                .await?
                .into()
            } else if accepted.contains(&MethodKind::KeyboardInteractive) {
                self.interactive(refused).await?
            } else {
                return Err(self.refused(&accepted, "Ce serveur refuse l'identification par mot de passe."));
            };
            match progress {
                Progress::Refused(methods) if !methods.is_empty() && !self.handle.is_closed() => {
                    accepted = methods;
                    refused = true;
                }
                Progress::Refused(methods) => {
                    return Err(self.refused(&methods, "Le serveur a refusé et fermé la connexion."));
                }
                done => return Ok(done),
            }
        }
    }

    /// Secret associé à la connexion, sinon saisie ou choix de l'utilisateur.
    async fn password(&mut self, refused: bool) -> Result<Secret, Stop> {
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
    async fn answer(&mut self, question: Question, category: SecretCategory) -> Result<Option<Secret>, Stop> {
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

    fn stored_name(&self) -> Option<String> {
        self.context.secrets.name(self.hop.login_secret.as_deref()?).ok()
    }

    async fn stored(&mut self) -> Result<Option<Stored>, Stop> {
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
    async fn remember(&mut self) {
        let (Some(pending), Some(connection)) = (self.pending.take(), self.hop.id.clone()) else { return };
        let mut name = format!("{}@{}", self.user, self.hop.name);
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
                let new = Kept { name: &name, category: *category, username: Some(&self.user), value };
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

    async fn interactive(&mut self, refused: bool) -> Result<Progress, Stop> {
        let start = self.handle.authenticate_keyboard_interactive_start(self.user.as_str(), None);
        let mut answer = reply(&self.hop.name, start).await?;
        loop {
            let (name, instructions, prompts) = match answer {
                Reply::Success => return Ok(Progress::Done),
                Reply::Failure { remaining_methods, partial_success: true } => {
                    return Ok(Progress::More(remaining_methods));
                }
                Reply::Failure { remaining_methods, .. } => return Ok(Progress::Refused(remaining_methods)),
                Reply::InfoRequest { name, instructions, prompts } => (name, instructions, prompts),
            };
            let mut values: Vec<Secret> = Vec::new();
            if prompts.len() > MAX_FIELDS {
                return Err(
                    AppError::new(ErrorCode::SshProtocol, "Le serveur pose trop de questions.").into()
                );
            }
            // La plupart des serveurs posent ainsi une simple question de mot de passe.
            let plain = matches!(&prompts[..], [only] if !only.echo && asks_password(&only.prompt))
                && instructions.trim().is_empty();
            if plain {
                values = vec![self.password(refused).await?];
            } else if !prompts.is_empty() {
                let fields = prompts
                    .iter()
                    .map(|p| InteractiveField { label: from_server(&p.prompt), echo: p.echo })
                    .collect();
                let question = Question::Interactive {
                    account: self.account.clone(),
                    title: from_server(&name),
                    instructions: from_server(&instructions),
                    fields,
                };
                match self.dialogue.ask(question).await? {
                    Answer::Fields { values: given } if given.len() == prompts.len() => values = given,
                    _ => return Err(unexpected()),
                }
            }
            let responses = values.iter().map(|value| value.expose().to_owned()).collect();
            answer = reply(&self.hop.name, self.handle.authenticate_keyboard_interactive_respond(responses))
                .await?;
        }
    }

    async fn key(&mut self, accepted: &MethodSet, path: Option<&str>) -> Result<Progress, Stop> {
        self.require_keys(accepted)?;
        let stored = if self.hop.auth == AuthMethod::Key { self.stored().await? } else { None };
        let key = match stored {
            Some(Stored { category: SecretCategory::SshKey, content }) => {
                let text = Zeroizing::new(content.value.expose().as_bytes().to_vec());
                let label = self.stored_name().unwrap_or_default();
                self.decode(text, label, content.passphrase).await?
            }
            stored => {
                let path = self.key_path(path)?;
                let text = read_key(&path).await?;
                self.decode(text, path.display().to_string(), stored.map(|s| s.content.value)).await?
            }
        };
        let hash_alg = self.hash_for(key.algorithm().is_rsa()).await;
        let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash_alg);
        match reply(&self.hop.name, self.handle.authenticate_publickey(self.user.as_str(), key)).await?.into()
        {
            Progress::Refused(methods) => {
                Err(self.refused(&methods, "Le serveur a refusé cette clé.").with_action(
                    "Vérifiez que sa clé publique figure dans ~/.ssh/authorized_keys sur le serveur.",
                ))
            }
            progress => Ok(progress),
        }
    }

    async fn agent(&mut self, accepted: &MethodSet) -> Result<Progress, Stop> {
        self.require_keys(accepted)?;
        let unavailable = |message: &str| {
            AppError::new(ErrorCode::SshAgent, message)
                .action("Chargez une clé avec ssh-add, ou choisissez une autre méthode.")
        };
        let mut agent = agent::open()
            .await
            .ok_or_else(|| unavailable("Aucun agent SSH ne répond sur cet ordinateur."))?;
        if let Some(binding) = self.handle.agent_session_binding() {
            // Facultatif : seuls les agents récents limitent une clé à certains serveurs.
            let _ = agent.bind_session(binding, false).await;
        }
        let identities = agent
            .request_identities()
            .await
            .map_err(|_| unavailable("L'agent SSH n'a pas donné la liste de ses clés."))?;
        if identities.is_empty() {
            return Err(unavailable("L'agent SSH ne contient aucune clé.").into());
        }
        let mut remaining = accepted.clone();
        for identity in identities.into_iter().take(MAX_AGENT_KEYS) {
            let user = self.user.as_str();
            let result = match identity {
                AgentIdentity::PublicKey { key, .. } => {
                    let hash_alg = self.hash_for(key.algorithm().is_rsa()).await;
                    self.handle.authenticate_publickey_with(user, key, hash_alg, &mut agent).await
                }
                AgentIdentity::Certificate { certificate, .. } => {
                    let hash_alg = self.hash_for(certificate.algorithm().is_rsa()).await;
                    self.handle.authenticate_certificate_with(user, certificate, hash_alg, &mut agent).await
                }
            };
            // L'agent peut refuser de signer, par exemple si l'utilisateur ne confirme pas : clé suivante.
            match result.map(Progress::from) {
                Ok(Progress::Refused(methods)) => remaining = methods,
                Ok(progress) => return Ok(progress),
                Err(_) => {}
            }
            if self.handle.is_closed() {
                break;
            }
        }
        Err(self
            .refused(&remaining, "Le serveur a refusé les clés de l'agent.")
            .with_action("Vérifiez qu'une de ces clés est autorisée sur le serveur."))
    }

    fn require_keys(&self, accepted: &MethodSet) -> Result<(), Stop> {
        if accepted.contains(&MethodKind::PublicKey) {
            return Ok(());
        }
        Err(self.refused(accepted, "Ce serveur refuse l'identification par clé."))
    }

    async fn hash_for(&self, rsa: bool) -> Option<HashAlg> {
        if !rsa {
            return None;
        }
        match self.handle.best_supported_rsa_hash().await {
            Ok(Some(Some(hash))) => Some(hash),
            // SHA-1 n'est utilisé que si l'utilisateur a autorisé les algorithmes anciens.
            _ if self.hop.legacy_algorithms => None,
            _ => Some(HashAlg::Sha512),
        }
    }

    fn key_path(&self, path: Option<&str>) -> Result<PathBuf, Stop> {
        let Some(path) = path else {
            let folder = self.context.home.join(".ssh");
            return DEFAULT_KEYS.iter().map(|name| folder.join(name)).find(|path| path.is_file()).ok_or_else(
                || {
                    AppError::new(ErrorCode::SshKeyFile, "Aucune clé privée n'est choisie.")
                        .action("Indiquez une clé dans la connexion ou dans son dossier.")
                        .into()
                },
            );
        };
        let relative = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\"));
        Ok(relative.map_or_else(|| PathBuf::from(path), |rest| self.context.home.join(rest)))
    }

    /// `label` désigne la clé si sa phrase secrète, absente ou fausse, doit être demandée.
    async fn decode(
        &mut self,
        text: Zeroizing<Vec<u8>>,
        label: String,
        mut passphrase: Option<Secret>,
    ) -> Result<PrivateKey, Stop> {
        loop {
            // Dériver la clé d'une phrase secrète est volontairement lent.
            let (content, given) = (text.clone(), passphrase.take());
            let asked = given.is_some();
            let decoded = tokio::task::spawn_blocking(move || {
                let text = std::str::from_utf8(&content).map_err(|_| keys::Error::CouldNotReadKey)?;
                keys::decode_secret_key(text, given.as_ref().map(Secret::expose))
            })
            .await
            .unwrap_or(Err(keys::Error::CouldNotReadKey));
            match decoded {
                Ok(key) => return Ok(key),
                Err(error) if asked || matches!(error, keys::Error::KeyIsEncrypted) => {
                    let question = Question::Passphrase {
                        key_path: label.clone(),
                        refused: asked,
                        can_save: self.hop.id.is_some() && self.hop.auth == AuthMethod::Key,
                        stored: self.stored_name(),
                    };
                    passphrase = self.answer(question, SecretCategory::Passphrase).await?;
                }
                Err(_) => {
                    return Err(AppError::new(
                        ErrorCode::SshKeyFile,
                        "Ce fichier n'est pas une clé privée que Vortex sait lire.",
                    )
                    .action("Choisissez la clé privée, pas le fichier .pub.")
                    .into());
                }
            }
        }
    }

    fn refused(&self, accepted: &MethodSet, message: &str) -> Stop {
        let names: Vec<_> = accepted
            .iter()
            .filter_map(|method| match method {
                MethodKind::Password => Some("mot de passe"),
                MethodKind::PublicKey => Some("clé SSH"),
                MethodKind::KeyboardInteractive => Some("questions du serveur"),
                _ => None,
            })
            .collect();
        let error = AppError::new(ErrorCode::SshAuthentication, message);
        Stop::Error(if names.is_empty() {
            error.action("Vérifiez l'utilisateur et vos identifiants.")
        } else {
            error.action(format!("Il accepte : {}.", names.join(", ")))
        })
    }
}

async fn read_key(path: &Path) -> Result<Zeroizing<Vec<u8>>, AppError> {
    tokio::fs::read(path).await.map(Zeroizing::new).map_err(|error| {
        AppError::new(ErrorCode::SshKeyFile, "Le fichier de la clé privée ne peut pas être lu.")
            .action("Vérifiez son chemin et ses droits.")
            .detail(error.kind().to_string())
    })
}

/// Attend la réponse du serveur à une demande d'identification. Sans limite, un serveur muet
/// laisserait la connexion en attente pour toujours.
async fn reply<T>(
    server: &str,
    request: impl Future<Output = Result<T, russh::Error>>,
) -> Result<T, AppError> {
    match timeout(REPLY_LIMIT, request).await {
        Ok(Ok(reply)) => Ok(reply),
        Ok(Err(error)) => Err(AppError::new(
            ErrorCode::SshAuthentication,
            format!("« {} » a coupé pendant l'identification.", server),
        )
        .action("Il limite peut-être le nombre d'essais. Attendez un peu avant de réessayer.")
        .detail(kind(&error))),
        Err(_) => Err(AppError::new(
            ErrorCode::SshAuthentication,
            format!("« {} » ne répond plus à la demande d'identification.", server),
        )
        .action("Réessayez. Si cela continue, vérifiez le service SSH de ce serveur.")),
    }
}

impl Stop {
    fn with_action(self, action: &str) -> Self {
        match self {
            Self::Error(error) => Self::Error(error.action(action)),
            other => other,
        }
    }
}

/// Texte d'un serveur pas encore identifié : ni séquence de contrôle, ni longueur sans limite.
fn from_server(text: &str) -> String {
    text.chars()
        .filter(|c| {
            *c == '\n' || !(c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        })
        .take(MAX_SERVER_TEXT)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[cfg(test)]
mod waiting {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn un_serveur_muet_n_est_pas_attendu_pour_toujours() {
        let error = reply::<()>("web", std::future::pending()).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::SshAuthentication);
        assert!(error.message.contains("ne répond plus"));
    }
}
