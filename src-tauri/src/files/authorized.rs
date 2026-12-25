//! Installation d'une clé publique dans `~/.ssh/authorized_keys`, comme le fait `ssh-copy-id`.

use super::Remote;
use super::names::join;
use crate::error::{AppError, AppResult};

const FOLDER_MODE: u32 = 0o700;
const FILE_MODE: u32 = 0o600;

/// Contenu à écrire, ou `None` si la clé y est déjà, avec ou sans options et commentaire.
fn with_key(current: &str, key: &str) -> AppResult<Option<String>> {
    let blob = key
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| AppError::invalid("Cette clé publique est illisible."))?;
    let known = current.lines().map(str::trim).filter(|line| !line.starts_with('#'));
    if known.flat_map(str::split_whitespace).any(|word| word == blob) {
        return Ok(None);
    }
    // Une dernière ligne sans retour absorberait la nouvelle clé.
    let gap = if current.is_empty() || current.ends_with('\n') { "" } else { "\n" };
    Ok(Some(format!("{current}{gap}{key}\n")))
}

impl Remote {
    /// `false` si le serveur acceptait déjà cette clé. Les clés présentes ne sont jamais retirées.
    pub async fn authorize(&self, key: &str) -> AppResult<bool> {
        if matches!(self, Self::Ftp(_)) {
            return Err(AppError::invalid("Une clé SSH s'installe par une connexion SSH ou SFTP."));
        }
        let home = self.list(None).await?.path;
        self.authorize_in(&home, key).await
    }

    pub(crate) async fn authorize_in(&self, home: &str, key: &str) -> AppResult<bool> {
        if key.contains(char::is_control) {
            return Err(AppError::invalid("Une clé publique tient sur une seule ligne."));
        }
        let home = self.list(Some(home)).await?;
        let folder = join(&home.path, ".ssh");
        if !home.entries.iter().any(|entry| entry.name == ".ssh") {
            self.create_folder(&folder).await?;
            self.set_mode(&folder, FOLDER_MODE).await?;
        }
        let path = join(&folder, "authorized_keys");
        let exists =
            self.list(Some(&folder)).await?.entries.iter().any(|entry| entry.name == "authorized_keys");
        if !exists {
            self.create_file(&path).await?;
            self.set_mode(&path, FILE_MODE).await?;
        }
        let file = self.read_text(&path).await?;
        let Some(text) = with_key(&file.text, key)? else { return Ok(false) };
        self.write_text(&path, &text, file.crlf, Some(file.version)).await?;
        tracing::info!("clé publique installée sur un serveur");
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_cle_n_est_ajoutee_qu_une_fois() {
        let added = with_key("", "ssh-ed25519 AAAA poste").unwrap().unwrap();
        assert_eq!(added, "ssh-ed25519 AAAA poste\n");
        assert_eq!(
            with_key("ssh-rsa BBBB", "ssh-ed25519 AAAA p").unwrap().unwrap(),
            "ssh-rsa BBBB\nssh-ed25519 AAAA p\n"
        );
        assert!(with_key("no-pty ssh-ed25519 AAAA autre nom\n", "ssh-ed25519 AAAA poste").unwrap().is_none());
        // Une clé en commentaire n'est pas acceptée par le serveur.
        assert!(with_key("# ssh-ed25519 AAAA\n", "ssh-ed25519 AAAA").unwrap().is_some());
        assert!(with_key("", "seul").is_err());
    }
}
