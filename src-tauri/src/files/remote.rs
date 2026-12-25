//! Fichiers d'un serveur, quel que soit le protocole.

use std::io;
use std::sync::Arc;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::SemaphorePermit;

use super::ftp::{self, Ftp};
use super::sftp::{self, Sftp};
use super::{FileEntry, FolderListing};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::ssh::Link;

pub enum Remote {
    Sftp(Box<Sftp>),
    Ftp(Arc<Ftp>),
}

pub type Reader = Box<dyn AsyncRead + Send + Unpin>;

/// Fichier en cours d'écriture sur le serveur.
pub enum Incoming {
    Sftp(Box<sftp::Incoming>),
    Ftp(Box<ftp::Incoming>),
}

impl Incoming {
    pub fn writer(&mut self) -> &mut (dyn AsyncWrite + Send + Unpin) {
        match self {
            Self::Sftp(incoming) => &mut incoming.file,
            Self::Ftp(incoming) => incoming.writer(),
        }
    }
}

/// Appelle la même méthode, quel que soit le protocole.
macro_rules! each {
    ($remote:expr, $files:ident => $call:expr) => {
        match $remote {
            Remote::Sftp($files) => $call,
            Remote::Ftp($files) => $call,
        }
    };
}

impl Remote {
    pub async fn open(link: Arc<Link>) -> AppResult<Arc<Self>> {
        Ok(Arc::new(Self::Sftp(Box::new(Sftp::open(link).await?))))
    }

    pub fn is_open(&self) -> bool {
        each!(self, files => files.is_open())
    }

    /// Même serveur, même s'il est joint par deux connexions différentes.
    pub fn same_server(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Sftp(one), Self::Sftp(other)) => one.same_server(other),
            (Self::Ftp(one), Self::Ftp(other)) => one.same_server(other),
            _ => false,
        }
    }

    /// À garder pendant une copie d'un fichier entre ces deux serveurs.
    pub(super) async fn turn(&self, target: &Self) -> Option<SemaphorePermit<'_>> {
        match self {
            Self::Ftp(files) if self.same_server(target) => files.turn().await,
            _ => None,
        }
    }

    pub(super) fn io_error(&self, error: &io::Error, path: &str) -> AppError {
        each!(self, files => files.io_error(error, path))
    }

    /// Sans chemin, le dossier personnel du compte.
    pub async fn list(&self, path: Option<&str>) -> AppResult<FolderListing> {
        each!(self, files => files.list(path).await)
    }

    /// Contenu d'un dossier. Les liens ne sont pas suivis.
    pub(super) async fn entries(&self, path: &str) -> AppResult<Vec<FileEntry>> {
        each!(self, files => files.entries(path).await)
    }

    /// `None` si rien ne porte ce nom. Un lien n'est pas suivi.
    pub(super) async fn look(&self, path: &str) -> AppResult<Option<FileEntry>> {
        each!(self, files => files.look(path).await)
    }

    /// Comme `look`, mais un lien donne sa cible.
    pub(super) async fn follow(&self, path: &str) -> AppResult<FileEntry> {
        each!(self, files => files.follow(path).await)
    }

    pub(super) async fn real_path(&self, path: &str) -> AppResult<String> {
        each!(self, files => files.real_path(path).await)
    }

    pub async fn create_folder(&self, path: &str) -> AppResult<()> {
        each!(self, files => files.create_folder(path).await)
    }

    pub async fn create_file(&self, path: &str) -> AppResult<()> {
        each!(self, files => files.create_file(path).await)
    }

    /// Renomme ou déplace. Rien n'est jamais remplacé.
    pub async fn rename(&self, from: &str, to: &str) -> AppResult<()> {
        each!(self, files => files.rename(from, to).await)
    }

    /// Supprime sans suivre les liens : le contenu de leur cible n'est jamais touché.
    pub async fn delete(&self, path: &str) -> AppResult<()> {
        each!(self, files => files.delete(path).await)
    }

    pub async fn set_mode(&self, path: &str, mode: u32) -> AppResult<()> {
        each!(self, files => files.set_mode(path, mode).await)
    }

    pub(super) async fn read(&self, path: &str) -> AppResult<Reader> {
        match self {
            Self::Sftp(files) => Ok(Box::new(files.read(path).await?)),
            Self::Ftp(files) => files.read(path).await,
        }
    }

    /// Ouvre un fichier à écrire. Il ne prend son nom définitif qu'une fois complet, sauf s'il faut
    /// réécrire l'existant sur place. `in_place` l'interdit au besoin.
    pub(super) async fn begin(
        &self,
        target: &str,
        mode: Option<u32>,
        replace: bool,
        in_place: bool,
    ) -> AppResult<Incoming> {
        Ok(match self {
            Self::Sftp(files) => {
                Incoming::Sftp(Box::new(files.begin(target, mode, replace, in_place).await?))
            }
            Self::Ftp(files) => Incoming::Ftp(Box::new(files.begin(target, replace, in_place).await?)),
        })
    }

    pub(super) async fn commit(&self, incoming: Incoming, modified: Option<i64>) -> AppResult<()> {
        match (self, incoming) {
            (Self::Sftp(files), Incoming::Sftp(incoming)) => files.commit(*incoming, modified).await,
            (Self::Ftp(files), Incoming::Ftp(incoming)) => files.commit(*incoming, modified).await,
            _ => Err(AppError::new(ErrorCode::Internal, "Le transfert a mélangé deux machines.")),
        }
    }

    /// Abandonne l'écriture et retire le fichier incomplet.
    pub(super) async fn discard(&self, incoming: Incoming) {
        match (self, incoming) {
            (Self::Sftp(files), Incoming::Sftp(incoming)) => files.discard(*incoming).await,
            (Self::Ftp(files), Incoming::Ftp(incoming)) => files.discard(*incoming).await,
            _ => {}
        }
    }
}
