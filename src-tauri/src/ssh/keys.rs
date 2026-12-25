//! Clés SSH : création, lecture et protection.

use std::path::Path;

use russh::keys::key::safe_rng;
use russh::keys::ssh_key::private::{KeypairData, RsaKeypair};
use russh::keys::ssh_key::public::KeyData;
use russh::keys::{self, Algorithm, EcdsaCurve, HashAlg, PrivateKey, PublicKey};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::secret::Secret;

/// Clé publique au format d'OpenSSH. `None` si une phrase secrète, absente ici, la cache.
pub fn public_key(text: &Secret, passphrase: Option<&Secret>) -> AppResult<Option<String>> {
    let text = text.expose();
    let public = match keys::decode_secret_key(text, passphrase.map(Secret::expose)) {
        Ok(key) => key.public_key().clone(),
        Err(_) if passphrase.is_some() => {
            return Err(AppError::new(
                ErrorCode::SshKeyFile,
                "La phrase secrète de cette clé est incorrecte.",
            ));
        }
        // Le format d'OpenSSH garde la clé publique lisible.
        Err(keys::Error::KeyIsEncrypted) => match PrivateKey::from_openssh(text) {
            Ok(key) => key.public_key().clone(),
            Err(_) => return Ok(None),
        },
        Err(_) => {
            return Err(AppError::new(
                ErrorCode::SshKeyFile,
                "Ce texte n'est pas une clé privée que Vortex sait lire.",
            )
            .action("Collez la clé privée entière, avec ses lignes BEGIN et END."));
        }
    };
    let mut public = public;
    public.set_comment("");
    public
        .to_openssh()
        .map(|text| Some(text.trim().to_owned()))
        .map_err(|_| AppError::new(ErrorCode::SshKeyFile, "La clé publique ne peut pas être calculée."))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum KeyKind {
    Ed25519,
    EcdsaP256,
    /// Pour les serveurs trop anciens pour les deux autres.
    Rsa4096,
}

/// Ce qu'une clé publique dit d'elle-même.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct KeyInfo {
    pub algorithm: String,
    pub bits: u32,
    pub fingerprint: String,
    /// RSA trop court, ou DSA : à remplacer.
    pub weak: bool,
}

/// Clé trouvée dans `~/.ssh`. Sa partie privée n'est pas lue au-delà de ce qui la décrit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LocalKey {
    /// Nom du fichier privé, ou du fichier public s'il est seul.
    pub file: String,
    pub comment: String,
    /// Absent si une phrase secrète cache la clé publique et qu'aucun fichier `.pub` ne l'accompagne.
    pub public_key: Option<String>,
    pub info: Option<KeyInfo>,
    pub private: bool,
    pub encrypted: bool,
    /// D'autres comptes de cette machine peuvent lire la clé privée.
    pub exposed: bool,
}

fn unusable(message: &str) -> AppError {
    AppError::new(ErrorCode::SshKeyFile, message)
}

fn written(key: &PrivateKey) -> AppResult<Secret> {
    // Par défaut, la bibliothèque suit Windows et ses fins de ligne, qu'OpenSSH refuse.
    let text = key.to_openssh(keys::ssh_key::LineEnding::LF);
    text.map(|text| Secret::new(text.as_str())).map_err(|_| unusable("La clé privée n'a pas pu être écrite."))
}

/// Texte de la clé privée, au format d'OpenSSH, chiffré si une phrase secrète est donnée.
/// Une clé RSA demande plusieurs secondes.
pub fn generate(kind: KeyKind, comment: &str, passphrase: Option<&Secret>) -> AppResult<Secret> {
    let failed = || unusable("La clé n'a pas pu être créée.");
    let mut rng = safe_rng();
    let key = match kind {
        KeyKind::Ed25519 => PrivateKey::random(&mut rng, Algorithm::Ed25519),
        KeyKind::EcdsaP256 => PrivateKey::random(&mut rng, Algorithm::Ecdsa { curve: EcdsaCurve::NistP256 }),
        KeyKind::Rsa4096 => {
            RsaKeypair::random(&mut rng, 4096).and_then(|pair| PrivateKey::new(KeypairData::Rsa(pair), ""))
        }
    };
    let mut key = key.map_err(|_| failed())?;
    key.set_comment(comment);
    if let Some(passphrase) = passphrase {
        key = key.encrypt(&mut rng, passphrase.expose()).map_err(|_| failed())?;
    }
    written(&key)
}

/// La même clé, protégée par `new`. Sans `new`, elle est rendue telle qu'elle est gardée.
pub fn protect(text: &Secret, current: Option<&Secret>, new: Option<&Secret>) -> AppResult<Secret> {
    let Some(new) = new else { return Ok(text.clone()) };
    let key = keys::decode_secret_key(text.expose(), current.map(Secret::expose)).map_err(|_| {
        unusable("Cette clé ne s'ouvre pas : sa phrase secrète manque ou n'est pas la bonne.")
            .action("Complétez-la dans les secrets, puis réessayez.")
    })?;
    let key = key
        .encrypt(&mut safe_rng(), new.expose())
        .map_err(|_| unusable("La clé n'a pas pu être protégée."))?;
    written(&key)
}

/// Lit une clé publique, avec ou sans commentaire.
pub fn describe(text: &str) -> Option<KeyInfo> {
    let key = PublicKey::from_openssh(text.trim()).ok()?;
    let (algorithm, bits) = match key.key_data() {
        KeyData::Ed25519(_) => ("Ed25519", 256),
        KeyData::SkEd25519(_) => ("Ed25519 (clé matérielle)", 256),
        KeyData::Rsa(rsa) => ("RSA", rsa.key_size()),
        KeyData::Dsa(_) => ("DSA", 1024),
        KeyData::Ecdsa(key) => match key.curve() {
            EcdsaCurve::NistP256 => ("ECDSA", 256),
            EcdsaCurve::NistP384 => ("ECDSA", 384),
            EcdsaCurve::NistP521 => ("ECDSA", 521),
        },
        KeyData::SkEcdsaSha2NistP256(_) => ("ECDSA (clé matérielle)", 256),
        _ => return None,
    };
    let weak = algorithm == "DSA" || (algorithm == "RSA" && bits < 2048);
    let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
    Some(KeyInfo { algorithm: algorithm.into(), bits, fingerprint, weak })
}

const MAX_KEY_FILE: u64 = 64 * 1024;

/// Texte d'un fichier qui a la taille d'une clé. Un lien ou un tube n'est pas suivi à l'aveugle.
pub fn read_key_file(path: &Path) -> Option<Secret> {
    let found = std::fs::metadata(path).ok()?;
    if !found.is_file() || found.len() > MAX_KEY_FILE {
        return None;
    }
    std::fs::read_to_string(path).ok().map(Secret::new)
}

#[cfg(unix)]
fn exposed(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|found| found.permissions().mode() & 0o077 != 0)
}

/// Windows hérite des droits du dossier personnel, déjà réservé à son propriétaire.
#[cfg(not(unix))]
fn exposed(_: &Path) -> bool {
    false
}

/// Clés d'un dossier, par nom. Un dossier absent n'en contient aucune.
pub fn local_keys(folder: &Path) -> Vec<LocalKey> {
    let Ok(items) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut names: Vec<String> =
        items.flatten().filter_map(|item| item.file_name().into_string().ok()).collect();
    names.sort();
    let public = |name: &str| {
        let text = read_key_file(&folder.join(name))?;
        PublicKey::from_openssh(text.expose().trim()).ok()
    };
    let mut keys = Vec::new();
    for name in &names {
        if let Some(stem) = name.strip_suffix(".pub") {
            // Elle apparaît déjà avec sa clé privée.
            if names.iter().any(|name| name == stem) {
                continue;
            }
            let Some(key) = public(name) else { continue };
            keys.push(local(name, Some(key), false, false, false));
            continue;
        }
        let path = folder.join(name);
        let Some(text) = read_key_file(&path).filter(|text| text.expose().contains("PRIVATE KEY-----"))
        else {
            continue;
        };
        let encrypted =
            matches!(keys::decode_secret_key(text.expose(), None), Err(keys::Error::KeyIsEncrypted));
        let key = public(&format!("{name}.pub"))
            .or_else(|| PublicKey::from_openssh(&public_key(&text, None).ok()??).ok());
        keys.push(local(name, key, true, encrypted, exposed(&path)));
    }
    keys
}

fn local(file: &str, key: Option<PublicKey>, private: bool, encrypted: bool, exposed: bool) -> LocalKey {
    let comment = key.as_ref().map(|key| key.comment().to_string()).unwrap_or_default();
    let public_key = key.and_then(|key| key.to_openssh().ok()).map(|text| text.trim().to_owned());
    let info = public_key.as_deref().and_then(describe);
    LocalKey { file: file.to_owned(), comment, public_key, info, private, encrypted, exposed }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn text(secret: &str) -> Secret {
        Secret::new(secret)
    }

    #[test]
    fn une_cle_creee_ici_est_lue_par_openssh() {
        let dir = tempfile::tempdir().unwrap();
        for kind in [KeyKind::Ed25519, KeyKind::EcdsaP256, KeyKind::Rsa4096] {
            let private = generate(kind, "poste de travail", None).unwrap();
            let public = public_key(&private, None).unwrap().unwrap();
            let info = describe(&public).unwrap();
            assert!(!info.weak);
            let path = dir.path().join(format!("{kind:?}"));
            crate::storage::private_file(&path, private.expose().as_bytes()).unwrap();
            let Ok(read) = Command::new("ssh-keygen").arg("-lf").arg(&path).output() else { return };
            let read = String::from_utf8_lossy(&[read.stdout, read.stderr].concat()).into_owned();
            assert!(read.starts_with(&format!("{} {}", info.bits, info.fingerprint)), "{read}");
            assert!(read.contains("poste de travail"), "{read}");
        }
    }

    #[test]
    fn une_phrase_secrete_protege_la_cle() {
        let private = generate(KeyKind::Ed25519, "", Some(&text("ouvre-toi"))).unwrap();
        assert!(public_key(&private, Some(&text("faux"))).is_err());
        assert!(public_key(&private, Some(&text("ouvre-toi"))).unwrap().is_some());
        // Changer la phrase demande l'ancienne.
        assert!(protect(&private, None, Some(&text("neuve"))).is_err());
        let changed = protect(&private, Some(&text("ouvre-toi")), Some(&text("neuve"))).unwrap();
        assert!(public_key(&changed, Some(&text("neuve"))).is_ok());
        assert!(public_key(&changed, Some(&text("ouvre-toi"))).is_err());
    }

    #[test]
    fn les_cles_d_un_dossier_sont_decrites() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, content: &str| std::fs::write(dir.path().join(name), content).unwrap();
        let open = generate(KeyKind::Ed25519, "a", None).unwrap();
        let locked = generate(KeyKind::Ed25519, "b", Some(&text("ouvre-toi"))).unwrap();
        write("id_ouverte", open.expose());
        write("id_protegee", locked.expose());
        write("seule.pub", &format!("{} une clé seule\n", public_key(&open, None).unwrap().unwrap()));
        write("known_hosts", "exemple ssh-ed25519 AAAA\n");
        write("config", "Host *\n");
        let keys = local_keys(dir.path());
        let names: Vec<_> = keys.iter().map(|key| (key.file.as_str(), key.private, key.encrypted)).collect();
        assert_eq!(
            names,
            [("id_ouverte", true, false), ("id_protegee", true, true), ("seule.pub", false, false)]
        );
        assert_eq!(keys[2].comment, "une clé seule");
        assert!(keys.iter().all(|key| key.info.is_some()));
        #[cfg(unix)]
        assert!(keys[0].exposed);
        assert!(local_keys(&dir.path().join("absent")).is_empty());
    }

    #[test]
    fn une_cle_trop_courte_est_signalee() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("courte");
        let made = Command::new("ssh-keygen")
            .args(["-q", "-t", "rsa", "-b", "1024", "-N", "", "-f"])
            .arg(&path)
            .status();
        if made.is_ok_and(|made| made.success()) {
            let public = std::fs::read_to_string(path.with_extension("pub")).unwrap();
            let info = describe(&public).unwrap();
            assert!(info.weak && info.bits == 1024, "{info:?}");
        }
        assert!(describe("pas une clé").is_none());
    }
}
