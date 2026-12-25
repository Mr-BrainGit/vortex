//! Fichiers d'un serveur. SFTP passe par une connexion SSH déjà ouverte : ni nouvelle identification, ni
//! commande exécutée sur le serveur. FTP a ses propres connexions.

mod authorized;
pub mod ftp;
mod ftp_list;
pub mod local;
mod names;
mod remote;
mod sftp;
mod text;
pub mod transfers;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub use remote::Remote;
pub use text::{TextFile, TextVersion};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum FileKind {
    Folder,
    File,
    /// Lien dont la cible n'existe pas, ou n'est pas accessible.
    BrokenLink,
    /// Périphérique, tube ou prise réseau.
    Other,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FileEntry {
    pub name: String,
    /// Pour un lien, nature de sa cible.
    pub kind: FileKind,
    pub link: bool,
    pub hidden: bool,
    #[ts(type = "number")]
    pub size: u64,
    /// Secondes depuis 1970.
    #[ts(type = "number | null")]
    pub modified: Option<i64>,
    /// Droits Unix, sans le type. Absents sous Windows.
    pub mode: Option<u32>,
}

/// Élément du chemin, du plus haut au plus profond.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct Crumb {
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FolderListing {
    pub path: String,
    pub crumbs: Vec<Crumb>,
    pub separator: String,
    pub entries: Vec<FileEntry>,
}

/// Que faire d'un fichier qui porte déjà ce nom à l'arrivée.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Conflict {
    Replace,
    Rename,
    Skip,
}
