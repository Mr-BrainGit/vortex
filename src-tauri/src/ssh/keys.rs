//! Clés privées gardées dans le coffre.

use russh::keys::{self, PrivateKey};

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
