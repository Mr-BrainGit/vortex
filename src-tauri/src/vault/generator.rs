//! Mots de passe et phrases secrètes tirés au hasard par le système.

use serde::Deserialize;
use ts_rs::TS;

use super::crypto::random;
use crate::error::{AppError, AppResult};
use crate::secret::Secret;

const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &str = "0123456789";
/// Sans espace, guillemet ni barre oblique inverse, que certains formulaires et shells supportent mal.
const SYMBOLS: &str = "!#%&()*+,-./:;<=>?@[]^_{|}~";
const LOOKALIKES: &str = "Il1O0o|";

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub enum Recipe {
    Password {
        length: u8,
        uppercase: bool,
        digits: bool,
        symbols: bool,
        lookalikes: bool,
    },
    /// Mots français courants, séparés par des tirets.
    Passphrase {
        words: u8,
    },
}

pub fn generate(recipe: &Recipe) -> AppResult<Secret> {
    match *recipe {
        Recipe::Password { length, uppercase, digits, symbols, lookalikes } => {
            if !(8..=128).contains(&length) {
                return Err(AppError::invalid("La longueur doit être comprise entre 8 et 128 caractères."));
            }
            let sets: Vec<Vec<char>> =
                [(true, LOWER), (uppercase, UPPER), (digits, DIGITS), (symbols, SYMBOLS)]
                    .into_iter()
                    .filter(|(wanted, _)| *wanted)
                    .map(|(_, set)| set.chars().filter(|c| lookalikes || !LOOKALIKES.contains(*c)).collect())
                    .collect();
            let all = sets.concat();
            // Un tirage où il manque une famille est recommencé en entier : aucune position n'est favorisée.
            loop {
                let mut text = String::with_capacity(length.into());
                for _ in 0..length {
                    text.push(all[below(all.len())?]);
                }
                let text = Secret::new(text);
                if sets.iter().all(|set| text.expose().contains(set.as_slice())) {
                    return Ok(text);
                }
            }
        }
        Recipe::Passphrase { words } => {
            if !(5..=12).contains(&words) {
                return Err(AppError::invalid("La phrase doit compter entre 5 et 12 mots."));
            }
            let list = words_without_accents();
            let mut text = String::with_capacity(usize::from(words) * 10);
            for index in 0..words {
                if index > 0 {
                    text.push('-');
                }
                text.push_str(list[below(list.len())?]);
            }
            Ok(Secret::new(text))
        }
    }
}

/// Liste française de BIP-39. Un accent se tape mal sur un clavier étranger : ces mots sont écartés.
fn words_without_accents() -> Vec<&'static str> {
    bip39::Language::French.word_list().iter().copied().filter(|word| word.is_ascii()).collect()
}

/// Entier uniforme entre 0 et `limit` exclu : un reste de division favoriserait les premiers.
fn below(limit: usize) -> AppResult<usize> {
    let limit = limit as u64;
    let zone = u64::MAX - u64::MAX % limit;
    loop {
        let value = u64::from_le_bytes(random()?);
        if value < zone {
            return Ok((value % limit) as usize);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_mot_de_passe_contient_chaque_famille_demandee() {
        let recipe =
            Recipe::Password { length: 8, uppercase: true, digits: true, symbols: true, lookalikes: false };
        for _ in 0..200 {
            let secret = generate(&recipe).unwrap();
            let text = secret.expose();
            assert_eq!(text.chars().count(), 8);
            for set in [LOWER, UPPER, DIGITS, SYMBOLS] {
                assert!(text.contains(|c| set.contains(c)));
            }
            assert!(!text.contains(|c| LOOKALIKES.contains(c)));
        }
    }

    #[test]
    fn une_phrase_est_faite_de_mots_sans_accent() {
        // 1 600 mots au moins : 10,6 bits par mot.
        assert!(words_without_accents().len() > 1600, "{}", words_without_accents().len());
        let secret = generate(&Recipe::Passphrase { words: 7 }).unwrap();
        assert_eq!(secret.expose().split('-').count(), 7);
        assert!(secret.expose().is_ascii());
        assert!(generate(&Recipe::Passphrase { words: 2 }).is_err());
    }

    #[test]
    fn le_tirage_couvre_tout_l_intervalle() {
        let mut seen = [0; 5];
        for _ in 0..1000 {
            seen[below(5).unwrap()] += 1;
        }
        assert!(seen.iter().all(|count| *count > 100), "{seen:?}");
    }
}
