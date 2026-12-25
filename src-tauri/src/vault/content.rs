//! Ce qu'un secret contient, et sa forme avant chiffrement.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use zeroize::Zeroizing;

use crate::error::{AppError, AppResult};
use crate::secret::{Secret, reveal, reveal_optional};

/// Une clé RSA de 16 384 bits tient dans 13 Kio.
const MAX_FIELD: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct SecretContent {
    /// Mot de passe, jeton, ou texte de la clé privée.
    #[serde(serialize_with = "reveal")]
    pub value: Secret,
    /// Pour une clé SSH protégée.
    #[serde(serialize_with = "reveal_optional")]
    pub passphrase: Option<Secret>,
    #[serde(serialize_with = "reveal_optional")]
    pub notes: Option<Secret>,
}

impl SecretContent {
    pub fn of(value: Secret) -> Self {
        Self { value, passphrase: None, notes: None }
    }

    pub fn checked(mut self) -> AppResult<Self> {
        self.passphrase = self.passphrase.filter(|text| !text.is_empty());
        self.notes = self.notes.filter(|text| !text.is_empty());
        if self.value.is_empty() {
            return Err(AppError::invalid("Le secret est vide."));
        }
        let fields = [Some(&self.value), self.passphrase.as_ref(), self.notes.as_ref()];
        if fields.into_iter().flatten().any(|text| text.expose().len() > MAX_FIELD) {
            return Err(AppError::invalid("Ce secret est trop long : 64 Kio au plus."));
        }
        Ok(self)
    }

    /// Champs précédés de leur longueur. La place est réservée d'avance : un agrandissement laisserait
    /// une copie en clair dans la mémoire.
    pub fn encode(&self) -> Zeroizing<Vec<u8>> {
        let fields = [Some(&self.value), self.passphrase.as_ref(), self.notes.as_ref()];
        let texts = fields.map(|field| field.map_or("", Secret::expose).as_bytes());
        let size = texts.iter().map(|text| text.len() + 4).sum();
        let mut bytes = Zeroizing::new(Vec::with_capacity(size));
        for text in texts {
            bytes.extend_from_slice(&u32::try_from(text.len()).unwrap_or(u32::MAX).to_le_bytes());
            bytes.extend_from_slice(text);
        }
        bytes
    }

    pub fn decode(mut bytes: &[u8]) -> Option<Self> {
        let mut next = || {
            let (length, rest) = bytes.split_first_chunk::<4>()?;
            let (text, rest) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
            bytes = rest;
            Some(Secret::new(std::str::from_utf8(text).ok()?))
        };
        let (value, passphrase, notes) = (next()?, next()?, next()?);
        let present = |text: Secret| Some(text).filter(|text| !text.is_empty());
        Some(Self { value, passphrase: present(passphrase), notes: present(notes) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_contenu_survit_a_son_codage() {
        let content = SecretContent {
            value: Secret::new("clé « à » protéger\n"),
            passphrase: None,
            notes: Some(Secret::new("note")),
        };
        assert_eq!(SecretContent::decode(&content.encode()).unwrap(), content);
        assert!(SecretContent::decode(&content.encode()[..7]).is_none());
        assert!(!format!("{content:?}").contains("protéger"));
    }
}
