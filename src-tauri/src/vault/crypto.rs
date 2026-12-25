//! Chiffrement du coffre : Argon2id, HKDF-SHA-256 et AES-256-GCM, par les bibliothèques RustCrypto.
//!
//! Le mot de passe maître donne une clé qui n'ouvre qu'une chose : la clé du coffre, tirée au hasard.
//! Chaque version de secret est chiffrée par une clé qui lui est propre, dérivée de celle du coffre et
//! de ses identifiants. Déplacer un contenu d'une ligne à l'autre de la base le rend donc illisible.

use std::time::{Duration, Instant};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::error::{AppError, AppResult, ErrorCode};

pub const SALT: usize = 16;
const NONCE: usize = 12;
/// Temps visé pour un déverrouillage, sur la machine qui crée le coffre.
const TARGET: Duration = Duration::from_millis(600);

pub type Key = Zeroizing<[u8; 32]>;

/// Coût d'Argon2id. Jamais en dessous du plancher, quelle que soit la machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cost {
    pub memory_kib: u32,
    pub iterations: u32,
    pub lanes: u32,
}

pub const FLOOR: Cost = Cost { memory_kib: 64 * 1024, iterations: 3, lanes: 1 };
/// Au-delà, une base ou un fichier fabriqué pourrait bloquer la machine.
const CEILING: Cost = Cost { memory_kib: 1024 * 1024, iterations: 64, lanes: 16 };

impl Cost {
    /// Allonge le calcul sur une machine rapide.
    pub fn calibrated() -> AppResult<Self> {
        let start = Instant::now();
        derive(b"mesure", &[0; SALT], FLOOR)?;
        let pass = start.elapsed().as_millis().max(1) / u128::from(FLOOR.iterations);
        let iterations = u32::try_from(TARGET.as_millis() / pass.max(1)).unwrap_or(FLOOR.iterations);
        Ok(Self { iterations: iterations.clamp(FLOOR.iterations, 16), ..FLOOR })
    }
}

fn broken() -> AppError {
    AppError::new(ErrorCode::VaultDamaged, "Ce contenu chiffré est abîmé ou a été modifié.")
        .action("Reprenez une sauvegarde ou un export du coffre.")
}

pub fn random<const N: usize>() -> AppResult<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| {
        AppError::new(ErrorCode::Internal, "Le système ne fournit pas de nombres aléatoires.")
    })?;
    Ok(bytes)
}

pub fn derive(password: &[u8], salt: &[u8], cost: Cost) -> AppResult<Key> {
    if cost.memory_kib > CEILING.memory_kib
        || cost.iterations > CEILING.iterations
        || cost.lanes > CEILING.lanes
    {
        return Err(broken());
    }
    let params = Params::new(cost.memory_kib, cost.iterations, cost.lanes, Some(32)).map_err(|_| broken())?;
    let mut key = Key::default();
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password, salt, &mut *key)
        .map_err(|_| broken())?;
    Ok(key)
}

/// Clé propre à un usage. `purpose` ne contient que des textes fixes et des identifiants.
pub fn subkey(key: &[u8], purpose: &str) -> AppResult<Key> {
    let mut derived = Key::default();
    Hkdf::<Sha256>::new(None, key).expand(purpose.as_bytes(), &mut *derived).map_err(|_| broken())?;
    Ok(derived)
}

/// Rend le nonce suivi du contenu chiffré. `context` est authentifié sans être écrit.
pub fn seal(key: &Key, context: &str, content: &[u8]) -> AppResult<Vec<u8>> {
    let nonce: [u8; NONCE] = random()?;
    let payload = Payload { msg: content, aad: context.as_bytes() };
    let sealed = Aes256Gcm::new(&(**key).into())
        .encrypt(&Nonce::from(nonce), payload)
        .map_err(|_| AppError::new(ErrorCode::Internal, "Le chiffrement a échoué."))?;
    Ok([nonce.as_slice(), &sealed].concat())
}

/// `None` si la clé est fausse ou le contenu modifié : rien ne permet de distinguer les deux.
pub fn open(key: &Key, context: &str, sealed: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let (nonce, content) = sealed.split_first_chunk::<NONCE>()?;
    let payload = Payload { msg: content, aad: context.as_bytes() };
    Aes256Gcm::new(&(**key).into()).decrypt(&Nonce::from(*nonce), payload).ok().map(Zeroizing::new)
}

pub fn open_key(key: &Key, context: &str, sealed: &[u8]) -> Option<Key> {
    let bytes = open(key, context, sealed)?;
    Some(Zeroizing::new(<[u8; 32]>::try_from(bytes.as_slice()).ok()?))
}

pub fn damaged() -> AppError {
    broken()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argon2id_suit_le_vecteur_de_la_rfc_9106() {
        // Annexe 5.3 : mémoire 32 Kio, 3 passages, 4 voies, secret et données associées.
        let params = argon2::ParamsBuilder::new()
            .m_cost(32)
            .t_cost(3)
            .p_cost(4)
            .data(argon2::AssociatedData::new(&[4; 12]).unwrap())
            .build()
            .unwrap();
        let mut out = [0; 32];
        Argon2::new_with_secret(&[3; 8], Algorithm::Argon2id, Version::V0x13, params)
            .unwrap()
            .hash_password_into(&[1; 32], &[2; 16], &mut out)
            .unwrap();
        assert_eq!(
            data_encoding::HEXLOWER.encode(&out),
            "0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659"
        );
    }

    #[test]
    fn un_contenu_ne_s_ouvre_qu_avec_sa_cle_et_son_contexte() {
        let key = Zeroizing::new(random().unwrap());
        let sealed = seal(&key, "a", b"bonjour").unwrap();
        assert_eq!(open(&key, "a", &sealed).unwrap().as_slice(), b"bonjour");
        assert!(open(&key, "b", &sealed).is_none());
        assert!(open(&Zeroizing::new(random().unwrap()), "a", &sealed).is_none());
        for index in 0..sealed.len() {
            let mut altered = sealed.clone();
            altered[index] ^= 1;
            assert!(open(&key, "a", &altered).is_none(), "octet {index}");
        }
        assert!(open(&key, "a", &sealed[..5]).is_none());
        assert_ne!(sealed, seal(&key, "a", b"bonjour").unwrap());
    }

    #[test]
    fn un_cout_demesure_est_refuse() {
        let cost = Cost { memory_kib: u32::MAX, ..FLOOR };
        assert_eq!(derive(b"x", &[0; SALT], cost).unwrap_err().code, ErrorCode::VaultDamaged);
    }
}
