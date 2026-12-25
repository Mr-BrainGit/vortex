//! Décision sur la clé d'un serveur. Une clé inconnue est soumise à l'utilisateur,
//! une clé différente de celle qui est connue bloque toujours la connexion.

use std::path::Path;

use data_encoding::BASE64;
use hmac::{Hmac, KeyInit, Mac};
use russh::keys::{HashAlg, PublicKey, PublicKeyBase64, parse_public_key_base64};
use sha1::Sha1;

use super::dialogue::KnownFingerprint;
use crate::error::AppResult;
use crate::storage::Database;

pub struct KnownKey {
    pub key: PublicKey,
    pub accepted_at: Option<String>,
}

#[derive(Default)]
pub struct KnownKeys {
    pub keys: Vec<KnownKey>,
    revoked: Vec<PublicKey>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Trusted,
    Unknown,
    Changed,
    Revoked,
}

pub fn algorithm(key: &PublicKey) -> String {
    let name = key.algorithm().to_string();
    name.strip_prefix("ssh-").unwrap_or(&name).to_uppercase()
}

pub fn fingerprint(key: &PublicKey) -> String {
    key.fingerprint(HashAlg::Sha256).to_string()
}

pub fn encode(key: &PublicKey) -> String {
    key.public_key_base64()
}

impl KnownKeys {
    /// Les clés approuvées dans Vortex passent avant celles de `known_hosts`, lu mais jamais modifié.
    pub fn load(database: &Database, known_hosts: &Path, host: &str, port: u16) -> AppResult<Self> {
        let text = std::fs::read(known_hosts).unwrap_or_default();
        let mut known = Self::parse(&String::from_utf8_lossy(&text), host, port);
        let accepted: Vec<KnownKey> = database
            .host_keys(host, port)?
            .into_iter()
            .filter_map(|stored| {
                let key = parse_public_key_base64(&stored.public_key).ok()?;
                Some(KnownKey { key, accepted_at: Some(stored.accepted_at) })
            })
            .collect();
        if !accepted.is_empty() {
            known.keys = accepted;
        }
        Ok(known)
    }

    fn parse(text: &str, host: &str, port: u16) -> Self {
        let host = host.to_lowercase();
        let name = if port == 22 { host } else { format!("[{host}]:{port}") };
        let mut known = Self::default();
        for line in text.lines() {
            let mut words = line.split_ascii_whitespace();
            let Some(first) = words.next().filter(|word| !word.starts_with('#')) else { continue };
            let (marker, hosts) =
                if first.starts_with('@') { (Some(first), words.next()) } else { (None, Some(first)) };
            let (Some(hosts), Some(_), Some(key)) = (hosts, words.next(), words.next()) else { continue };
            if !matches_host(hosts, &name) {
                continue;
            }
            let Ok(key) = parse_public_key_base64(key) else { continue };
            match marker {
                None => known.keys.push(KnownKey { key, accepted_at: None }),
                Some("@revoked") => known.revoked.push(key),
                // Les autorités de certification ne sont pas encore prises en charge.
                Some(_) => {}
            }
        }
        known
    }

    /// Une clé d'un autre type que celle qui est connue compte comme un changement :
    /// sinon, il suffirait d'en présenter une pour passer du blocage à une simple question.
    pub fn judge(&self, offered: &PublicKey) -> Verdict {
        let same = |key: &PublicKey| key.key_data() == offered.key_data();
        if self.revoked.iter().any(same) {
            Verdict::Revoked
        } else if self.keys.iter().any(|known| same(&known.key)) {
            Verdict::Trusted
        } else if self.keys.is_empty() {
            Verdict::Unknown
        } else {
            Verdict::Changed
        }
    }

    pub fn describe(&self) -> Vec<KnownFingerprint> {
        self.keys
            .iter()
            .map(|known| KnownFingerprint {
                algorithm: algorithm(&known.key),
                fingerprint: fingerprint(&known.key),
                accepted_at: known.accepted_at.clone(),
            })
            .collect()
    }
}

/// Noms séparés par des virgules : exacts, avec `*` et `?`, exclus par `!`, ou hachés.
fn matches_host(patterns: &str, name: &str) -> bool {
    let mut found = false;
    for pattern in patterns.split(',') {
        if let Some(hashed) = pattern.strip_prefix("|1|") {
            found |= matches_hash(hashed, name);
        } else if let Some(excluded) = pattern.strip_prefix('!') {
            if wildcard(excluded.to_lowercase().as_bytes(), name.as_bytes()) {
                return false;
            }
        } else {
            found |= wildcard(pattern.to_lowercase().as_bytes(), name.as_bytes());
        }
    }
    found
}

fn matches_hash(hashed: &str, name: &str) -> bool {
    let Some((salt, hash)) = hashed.split_once('|') else { return false };
    let (Ok(salt), Ok(hash)) = (BASE64.decode(salt.as_bytes()), BASE64.decode(hash.as_bytes())) else {
        return false;
    };
    Hmac::<Sha1>::new_from_slice(&salt)
        .is_ok_and(|mac| mac.chain_update(name.as_bytes()).verify_slice(&hash).is_ok())
}

/// Temps borné par le produit des longueurs, même avec beaucoup d'étoiles.
fn wildcard(pattern: &[u8], text: &[u8]) -> bool {
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        match pattern.get(p) {
            Some(b'*') => {
                star = Some((p, t));
                p += 1;
            }
            Some(&c) if c == b'?' || c == text[t] => {
                p += 1;
                t += 1;
            }
            _ => {
                let Some((back, from)) = star else { return false };
                star = Some((back, from + 1));
                p = back + 1;
                t = from + 1;
            }
        }
    }
    pattern[p..].iter().all(|&c| c == b'*')
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ";
    const B: &str = "AAAAC3NzaC1lZDI1NTE5AAAAILIG2T/B0l0gaqj3puu510tu9N1OkQ4znY3LYuEm5zCF";

    fn key(text: &str) -> PublicKey {
        parse_public_key_base64(text).unwrap()
    }

    fn judge(file: &str, host: &str, port: u16, offered: &str) -> Verdict {
        KnownKeys::parse(file, host, port).judge(&key(offered))
    }

    #[test]
    fn known_hosts_est_lu_avec_ses_variantes() {
        let hashed = format!(
            "|1|O33ESRMWPVkMYIwJ1Uw+n877jTo=|nuuC5vEqXlEZ/8BXQR7m619W6Ak= ssh-ed25519 {B}\n# {A}\n\nabc"
        );
        assert_eq!(judge(&hashed, "example.com", 22, B), Verdict::Trusted);
        assert_eq!(judge(&hashed, "example.org", 22, B), Verdict::Unknown);
        let file =
            format!("[Web.Lan]:2222,192.0.2.4\tssh-ed25519   {A} commentaire\n*.lan,!db.lan ssh-ed25519 {B}");
        assert_eq!(judge(&file, "web.lan", 2222, A), Verdict::Trusted);
        assert_eq!(judge(&file, "192.0.2.4", 22, A), Verdict::Trusted);
        assert_eq!(judge(&file, "WEB.lan", 22, B), Verdict::Trusted);
        assert_eq!(judge(&file, "db.lan", 22, B), Verdict::Unknown);
    }

    #[test]
    fn une_cle_differente_ou_revoquee_est_bloquee() {
        let file = format!("h ssh-ed25519 {A}");
        assert_eq!(judge(&file, "h", 22, B), Verdict::Changed);
        let file =
            format!("h ssh-ed25519 {A}\n@revoked * ssh-ed25519 {A}\n@cert-authority h ssh-ed25519 {B}");
        assert_eq!(judge(&file, "h", 22, A), Verdict::Revoked);
        assert_eq!(judge(&file, "h", 22, B), Verdict::Changed);
    }

    #[test]
    fn l_accord_donne_dans_vortex_passe_avant_known_hosts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("known_hosts");
        std::fs::write(&path, format!("h ssh-ed25519 {A}")).unwrap();
        let db = Database::in_memory().unwrap();
        db.accept_host_key("h", 22, &encode(&key(B))).unwrap();
        let known = KnownKeys::load(&db, &path, "h", 22).unwrap();
        assert_eq!((known.judge(&key(B)), known.judge(&key(A))), (Verdict::Trusted, Verdict::Changed));
        assert!(known.describe()[0].accepted_at.is_some());
        assert_eq!(known.describe()[0].algorithm, "ED25519");
    }

    #[test]
    fn les_jokers_restent_rapides() {
        assert!(wildcard(b"*a*b?", b"xxaxxbc"));
        assert!(!wildcard("*a".repeat(60).as_bytes(), "a".repeat(59).as_bytes()));
    }

    #[test]
    fn un_known_hosts_abime_ne_fait_rien_planter() {
        let sample = "@revoked *.exemple,!b ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ\n\
                      |1|c2Vs|aGFjaGU= ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ x";
        crate::hostile::feed(sample, |text| drop(KnownKeys::parse(text, "a.exemple", 2222)));
    }
}
