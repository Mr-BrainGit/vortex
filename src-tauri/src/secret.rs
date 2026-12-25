//! Texte confidentiel. Impossible à afficher, effacé de la mémoire après usage.

use serde::{Deserialize, Deserializer, Serializer};
use ts_rs::TS;
use zeroize::Zeroizing;

#[derive(Clone, PartialEq, Eq, TS)]
#[ts(type = "string")]
pub struct Secret(Zeroizing<String>);

impl Secret {
    pub fn new(text: impl Into<String>) -> Self {
        Self(Zeroizing::new(text.into()))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<'de> Deserialize<'de> for Secret {
    fn deserialize<D: Deserializer<'de>>(source: D) -> Result<Self, D::Error> {
        String::deserialize(source).map(Self::new)
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(…)")
    }
}

/// À citer champ par champ : aucun secret ne part vers l'interface sans que ce soit écrit.
pub fn reveal<S: Serializer>(secret: &Secret, target: S) -> Result<S::Ok, S::Error> {
    target.serialize_str(secret.expose())
}

pub fn reveal_optional<S: Serializer>(secret: &Option<Secret>, target: S) -> Result<S::Ok, S::Error> {
    match secret {
        Some(secret) => target.serialize_some(secret.expose()),
        None => target.serialize_none(),
    }
}
