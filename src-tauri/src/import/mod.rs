//! Lecture des fichiers d'autres outils. Rien n'est exécuté, rien n'est écrit : on produit un aperçu.

mod mobaxterm;
mod ssh_config;
mod vortex;

use std::path::Path;

pub use vortex::write as write_export;

use crate::error::{AppError, AppResult};
use crate::storage::{AuthMethod, ConnectionDraft, ConnectionOptions, ImportItem, ImportPreview, Protocol};

/// Bien au-delà d'un vrai fichier de connexions, et assez bas pour ne pas saturer la mémoire.
const MAX_BYTES: u64 = 5 * 1024 * 1024;

fn read(path: &Path) -> AppResult<Vec<u8>> {
    let size = std::fs::metadata(path)?.len();
    if size > MAX_BYTES {
        return Err(AppError::invalid("Ce fichier est trop volumineux pour une liste de connexions."));
    }
    Ok(std::fs::read(path)?)
}

/// Le format est reconnu par le contenu : l'extension peut mentir.
pub fn read_file(path: &Path, home: &Path) -> AppResult<ImportPreview> {
    let text = mobaxterm::decode(&read(path)?);
    let start = text.trim_start_matches('\u{feff}').trim_start();
    if start.starts_with('{') {
        vortex::parse(start)
    } else if text.lines().any(|line| line.trim_start().starts_with("[Bookmarks")) {
        Ok(mobaxterm::parse(&text))
    } else {
        let preview = ssh_config::parse(path, home)?;
        if preview.items.is_empty() && preview.skipped.is_empty() {
            return Err(AppError::invalid("Aucune connexion reconnue dans ce fichier.")
                .action("Choisissez un export Vortex, un export MobaXterm ou une configuration SSH."));
        }
        Ok(preview)
    }
}

/// `None` si l'utilisateur n'a pas de `~/.ssh/config`.
pub fn read_user_ssh_config(home: &Path) -> AppResult<Option<ImportPreview>> {
    let path = home.join(".ssh").join("config");
    if path.is_file() { ssh_config::parse(&path, home).map(Some) } else { Ok(None) }
}

fn draft(name: &str, host: &str) -> ConnectionDraft {
    ConnectionDraft {
        name: name.to_owned(),
        folder_id: None,
        protocol: Protocol::Ssh,
        host: host.to_owned(),
        port: 22,
        username: None,
        auth_method: AuthMethod::Ask,
        jump_connection_id: None,
        login_secret_id: None,
        sudo_secret_id: None,
        options: ConnectionOptions::default(),
        tags: vec![],
        description: None,
        color: None,
        icon: None,
    }
}

fn item(key: String, connection: ConnectionDraft) -> ImportItem {
    ImportItem {
        key,
        selected: true,
        duplicate: false,
        favorite: false,
        folder_path: vec![],
        jump_key: None,
        warnings: vec![],
        connection,
    }
}

/// Cherche le bastion parmi les entrées lues. S'il n'y figure pas, il est ajouté à l'aperçu.
fn link_jump(preview: &mut ImportPreview, index: usize, host: &str, port: u16, username: Option<String>) {
    let same = |i: &ImportItem| {
        let c = &i.connection;
        c.host.eq_ignore_ascii_case(host) && c.port == port && (username.is_none() || c.username == username)
    };
    let key = match preview.items.iter().find(|i| same(i)) {
        Some(found) => found.key.clone(),
        None => {
            let mut connection = draft(&format!("Bastion {host}"), host);
            connection.port = port;
            connection.username = username;
            let key = format!("bastion:{}", preview.items.len());
            let before = preview.items.len();
            preview.push(item(key.clone(), connection));
            if preview.items.len() == before {
                // Bastion invalide : on n'importe pas une connexion qui partirait en direct.
                let refused = preview.items.remove(index);
                preview.skipped.push(crate::storage::SkippedEntry {
                    name: refused.connection.name,
                    reason: "Son bastion n'est pas valide.".to_owned(),
                });
                return;
            }
            key
        }
    };
    preview.items[index].jump_key = Some(key);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_format_est_reconnu_par_le_contenu() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("liste.txt");
        for (content, source) in [
            ("[Bookmarks]\r\nSubRep=\r\nImgNum=42\r\nweb=#109#0%h%22%u%", "MobaXterm"),
            ("Host web\n  HostName h", "Configuration SSH"),
        ] {
            std::fs::write(&path, content).unwrap();
            let preview = read_file(&path, dir.path()).unwrap();
            assert_eq!((preview.source.as_str(), preview.items.len()), (source, 1));
        }
        std::fs::write(&path, "bonjour").unwrap();
        assert!(read_file(&path, dir.path()).is_err());
    }
}
