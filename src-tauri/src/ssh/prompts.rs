//! Reconnaît un programme distant qui attend un mot de passe, comme `sudo`.
//!
//! Rien ici n'envoie quoi que ce soit : un programme malveillant peut imiter cette question. Elle fait
//! seulement apparaître une proposition, et c'est l'utilisateur qui décide.

use std::sync::{Mutex, PoisonError};

use serde::Serialize;
use ts_rs::TS;

use super::colors::plain;

/// Fin de sortie examinée. Une question tient sur une ligne.
const TAIL: usize = 1024;
const MAX_LINE: usize = 200;
const PASSWORD_WORDS: [&str; 14] = [
    "password",
    "mot de passe",
    "passwort",
    "contraseña",
    "senha",
    "palavra-passe",
    "parola",
    "wachtwoord",
    "lösenord",
    "hasło",
    "пароль",
    "密码",
    "密碼",
    "パスワード",
];
/// Un code à usage unique n'est pas dans le coffre.
const ONE_TIME_WORDS: [&str; 6] = ["one-time", "one time", "otp", "usage unique", "verification", "token"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PasswordPrompt {
    pub id: u32,
    /// Question du programme, telle qu'elle est affichée.
    pub text: String,
    pub sudo: bool,
    /// Compte dont `sudo` attend le mot de passe, s'il le dit.
    pub user: Option<String>,
}

/// Le texte demande-t-il un mot de passe durable ?
pub fn asks_password(text: &str) -> bool {
    let text = text.to_lowercase();
    PASSWORD_WORDS.iter().any(|word| text.contains(word))
        && !ONE_TIME_WORDS.iter().any(|word| text.contains(word))
}

/// Question ouverte dans un terminal. Son numéro évite de répondre à une question déjà passée : le
/// mot de passe deviendrait une commande, visible à l'écran et dans l'historique du serveur.
#[derive(Default)]
pub struct Prompts(Mutex<State>);

#[derive(Default)]
struct State {
    last: u32,
    open: bool,
}

impl Prompts {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn announce(&self) -> u32 {
        let mut state = self.state();
        state.last = state.last.wrapping_add(1);
        state.open = true;
        state.last
    }

    pub fn withdraw(&self) {
        self.state().open = false;
    }

    /// `true` une seule fois, si cette question attend toujours.
    pub fn take(&self, id: u32) -> bool {
        let mut state = self.state();
        let valid = state.open && state.last == id;
        state.open &= !valid;
        valid
    }
}

/// Suit la dernière ligne affichée par un terminal.
#[derive(Default)]
pub struct Watcher {
    line: Vec<u8>,
    announced: bool,
}

impl Watcher {
    /// `true` si la question annoncée n'est plus d'actualité.
    pub fn follow(&mut self, output: &[u8], prompts: &Prompts) -> bool {
        match output.iter().rposition(|byte| *byte == b'\n') {
            Some(end) => {
                self.line.clear();
                self.line.extend_from_slice(&output[end + 1..]);
            }
            None => self.line.extend_from_slice(output),
        }
        self.line.drain(..self.line.len().saturating_sub(TAIL));
        prompts.withdraw();
        std::mem::take(&mut self.announced)
    }

    /// Question en attente, pas encore annoncée.
    pub fn waiting(&self) -> bool {
        !self.announced && parse(&self.line).is_some()
    }

    pub fn announce(&mut self, prompts: &Prompts) -> Option<PasswordPrompt> {
        let (text, sudo, user) = parse(&self.line)?;
        self.announced = true;
        Some(PasswordPrompt { id: prompts.announce(), text, sudo, user })
    }
}

fn parse(line: &[u8]) -> Option<(String, bool, Option<String>)> {
    let text = plain(&String::from_utf8_lossy(line));
    let text = text.trim();
    let question = text.strip_suffix([':', '：'])?.trim_end();
    if text.chars().count() > MAX_LINE || !asks_password(question) {
        return None;
    }
    let sudo = question.starts_with("[sudo");
    // « [sudo] password for deploy », « [sudo] Mot de passe de deploy » : le compte vient en dernier.
    let user = question
        .rsplit_once(char::is_whitespace)
        .map(|(_, last)| last.trim_matches(['«', '»', '"', '\'', '“', '”']))
        .filter(|last| sudo && !last.is_empty() && !asks_password(last) && *last != "passe")
        .map(str::to_owned);
    Some((text.to_owned(), sudo, user))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(line: &str) -> Option<(bool, Option<String>)> {
        parse(line.as_bytes()).map(|(_, sudo, user)| (sudo, user))
    }

    #[test]
    fn les_questions_de_sudo_sont_reconnues() {
        let user = |name: &str| Some((true, Some(name.to_owned())));
        assert_eq!(seen("[sudo] password for deploy: "), user("deploy"));
        assert_eq!(seen("[sudo] Mot de passe de deploy\u{a0}: "), user("deploy"));
        assert_eq!(seen("[sudo] Passwort für deploy: "), user("deploy"));
        assert_eq!(seen("\x1b[1;31m[sudo] password for deploy: \x1b[0m"), user("deploy"));
        assert_eq!(seen("[sudo: authenticate] Password: "), Some((true, None)));
        assert_eq!(seen("[sudo] Mot de passe : "), Some((true, None)));
        assert_eq!(seen("Password:"), Some((false, None)));
        assert_eq!(seen("deploy@web-01's password: "), Some((false, None)));
    }

    #[test]
    fn le_reste_ne_declenche_rien() {
        for line in [
            "",
            "deploy@web-01:~$ ",
            "[sudo] password for deploy: ***",
            "Verification code:",
            "One-time password:",
            "[sudo] ",
            "password: hunter2",
            "Enter file in which to save the key:",
        ] {
            assert_eq!(seen(line), None, "{line}");
        }
        assert_eq!(seen(&format!("{} password:", "x".repeat(300))), None);
    }

    #[test]
    fn une_question_passee_ne_recoit_rien() {
        let (mut watcher, prompts) = (Watcher::default(), Prompts::default());
        assert!(!watcher.follow(b"$ sudo id\r\n[sudo] password", &prompts));
        assert!(!watcher.waiting());
        watcher.follow(b" for deploy: ", &prompts);
        assert!(watcher.waiting());
        let prompt = watcher.announce(&prompts).unwrap();
        assert!(!watcher.waiting());
        assert!(!prompts.take(prompt.id + 1));
        assert!(prompts.take(prompt.id));
        assert!(!prompts.take(prompt.id));

        // Mauvais mot de passe : la question suivante a un autre numéro.
        assert!(watcher.follow(b"\r\nSorry, try again.\r\n[sudo] password for deploy: ", &prompts));
        let second = watcher.announce(&prompts).unwrap();
        assert_ne!(second.id, prompt.id);
        // sudo abandonne et rend la main au shell.
        assert!(watcher.follow(b"\r\nsudo: timed out\r\n$ ", &prompts));
        assert!(!prompts.take(second.id));
    }

    #[test]
    fn une_sortie_abimee_ne_fait_rien_planter() {
        let prompts = Prompts::default();
        let mut watcher = Watcher::default();
        crate::hostile::feed("\x1b[31m[sudo]\x1b[0m Mot de passe de « deploy » : ", |text| {
            watcher.follow(text.as_bytes(), &prompts);
            watcher.announce(&prompts);
            crate::ssh::colors::at_prompt(text.as_bytes());
        });
    }
}
