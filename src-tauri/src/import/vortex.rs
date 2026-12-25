//! Format d'échange de Vortex : JSON versionné, sans aucun secret.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::storage::{ImportFolder, ImportItem, ImportPreview};

const FORMAT: &str = "vortex-connections";
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    version: u32,
    folders: Vec<ImportFolder>,
    connections: Vec<ImportItem>,
}

pub fn parse(text: &str) -> AppResult<ImportPreview> {
    let unreadable = || AppError::invalid("Ce fichier n'est pas un export Vortex lisible.");
    let header: serde_json::Value = serde_json::from_str(text).map_err(|_| unreadable())?;
    if header["format"] != FORMAT {
        return Err(unreadable());
    }
    if header["version"].as_u64().is_none_or(|version| version > u64::from(VERSION)) {
        return Err(AppError::invalid("Cet export vient d'une version plus récente de Vortex.")
            .action("Installez la dernière version de Vortex."));
    }
    let file: File = serde_json::from_value(header).map_err(|_| unreadable())?;
    let mut preview =
        ImportPreview { source: "Export Vortex".to_owned(), folders: file.folders, ..Default::default() };
    for item in file.connections {
        preview.push(item);
    }
    Ok(preview)
}

/// Le fichier cite des adresses internes : seul son propriétaire peut le lire.
pub fn write(path: &Path, folders: Vec<ImportFolder>, connections: Vec<ImportItem>) -> AppResult<()> {
    let file = File { format: FORMAT.to_owned(), version: VERSION, folders, connections };
    let json = serde_json::to_vec_pretty(&file)
        .map_err(|_| AppError::invalid("Les connexions n'ont pas pu être préparées pour l'export."))?;
    crate::storage::private_file(path, &json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_export_se_relit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("export.json");
        let items = vec![super::super::item("1".into(), super::super::draft("web", "h"))];
        write(&path, vec![], items.clone()).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(parse(&std::fs::read_to_string(&path).unwrap()).unwrap().items, items);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn un_autre_json_ou_une_version_future_est_refuse() {
        assert!(parse(r#"{"a":1}"#).is_err());
        let error = parse(r#"{"format":"vortex-connections","version":2}"#).unwrap_err();
        assert!(error.message.contains("plus récente"));
    }
}
