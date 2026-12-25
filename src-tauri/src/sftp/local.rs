//! Fichiers de cette machine. L'interface en voit les noms, jamais le contenu : il ne sort que
//! par un transfert demandé.

use std::fs::{self, Metadata};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use serde::Serialize;
use tokio::fs::File;
use ts_rs::TS;

use super::names::local_name;
use super::remote::taken;
use super::{Crumb, FileEntry, FileKind, FolderListing};
use crate::error::{AppError, AppResult, ErrorCode};

/// Raccourci vers un dossier courant ou un disque.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct LocalPlace {
    pub name: String,
    pub path: String,
}

/// Accès aux fichiers de cette machine, sauf au dossier de données de Vortex : sa base et le coffre
/// n'ont rien à faire dans un transfert.
#[derive(Debug, Clone)]
pub struct Local {
    private: PathBuf,
}

pub struct Incoming {
    pub file: File,
    target: PathBuf,
    temporary: PathBuf,
    permissions: Option<fs::Permissions>,
    replaces: bool,
}

pub(super) fn failure(error: &io::Error, path: &Path) -> AppError {
    let name = path.file_name().map_or_else(|| path.display().to_string(), |name| name.display().to_string());
    match error.kind() {
        io::ErrorKind::NotFound => {
            AppError::new(ErrorCode::NotFound, format!("« {name} » n'existe plus sur cet ordinateur."))
                .action("Actualisez le dossier.")
        }
        io::ErrorKind::PermissionDenied => AppError::new(
            ErrorCode::FileDenied,
            format!("Cet ordinateur refuse l'accès à « {name} »."),
        )
        .action(if cfg!(target_os = "macos") {
            "Autorisez Vortex dans Réglages Système, Confidentialité et sécurité, Fichiers et dossiers."
        } else {
            "Vérifiez les droits de cet élément."
        }),
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => {
            AppError::new(ErrorCode::StorageUnavailable, "Il n'y a plus assez de place sur cet ordinateur.")
        }
        _ => AppError::new(ErrorCode::FileFailed, format!("« {name} » est inaccessible sur cet ordinateur.")),
    }
    .detail(error.kind().to_string())
}

impl Local {
    pub fn new(private: PathBuf) -> Self {
        Self { private: private.canonicalize().unwrap_or(private) }
    }

    /// Chemin absolu et réel, hors des données de Vortex.
    pub(super) fn allowed(&self, path: &str) -> AppResult<PathBuf> {
        let path = Path::new(path);
        let relative = !path.is_absolute()
            || path.components().any(|part| matches!(part, Component::ParentDir | Component::CurDir));
        if relative {
            return Err(AppError::invalid("Ce chemin n'est pas valable sur cet ordinateur."));
        }
        // Le dernier élément peut ne pas exister encore : son dossier, lui, doit exister.
        let real = match (path.canonicalize(), path.parent(), path.file_name()) {
            (Ok(real), ..) => real,
            (Err(_), Some(parent), Some(name)) => {
                parent.canonicalize().map_err(|error| failure(&error, parent))?.join(name)
            }
            (Err(error), ..) => return Err(failure(&error, path)),
        };
        if real.starts_with(&self.private) {
            return Err(AppError::new(ErrorCode::FileDenied, "Ce dossier contient les données de Vortex.")
                .action("Pour les sauvegarder, utilisez les exports de Vortex."));
        }
        Ok(path.to_owned())
    }

    pub fn list(&self, path: &str) -> AppResult<FolderListing> {
        let path = self.allowed(path)?;
        let mut entries = Vec::new();
        for item in fs::read_dir(&path).map_err(|error| failure(&error, &path))? {
            let item = item.map_err(|error| failure(&error, &path))?;
            // Un nom illisible en Unicode ne pourrait pas être désigné ensuite.
            let Ok(name) = item.file_name().into_string() else { continue };
            if let Ok(own) = item.metadata() {
                entries.push(entry(name, &own, &item.path()));
            }
        }
        let crumbs = path
            .ancestors()
            .map(|part| Crumb {
                name: part
                    .file_name()
                    .map_or_else(|| part.display().to_string(), |name| name.display().to_string()),
                path: part.display().to_string(),
            })
            .collect::<Vec<_>>();
        Ok(FolderListing {
            path: path.display().to_string(),
            crumbs: crumbs.into_iter().rev().collect(),
            separator: std::path::MAIN_SEPARATOR_STR.into(),
            entries,
        })
    }

    pub fn exists(&self, path: &str) -> AppResult<()> {
        let path = self.allowed(path)?;
        fs::symlink_metadata(&path).map(drop).map_err(|error| failure(&error, &path))
    }

    pub fn create_folder(&self, folder: &str, name: &str) -> AppResult<()> {
        let path = self.allowed(folder)?.join(local_name(name)?);
        fs::create_dir(&path).map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists { taken(name) } else { failure(&error, &path) }
        })
    }

    /// `None` si rien ne porte ce nom. Un lien n'est pas suivi.
    pub(super) async fn look(path: &Path) -> AppResult<Option<FileEntry>> {
        match tokio::fs::symlink_metadata(path).await {
            Ok(own) => Ok(Some(entry(file_name(path)?.to_owned(), &own, path))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(failure(&error, path)),
        }
    }

    /// Prépare un fichier à écrire. Il ne prend son nom qu'une fois complet.
    pub(super) async fn begin(target: &Path, mode: Option<u32>, replace: bool) -> AppResult<Incoming> {
        let name = file_name(target)?;
        local_name(name)?;
        let mut target = target.to_owned();
        let existing = Self::look(&target).await?;
        let mut permissions = None;
        if let Some(existing) = &existing {
            if existing.kind == FileKind::Folder {
                return Err(AppError::new(
                    ErrorCode::FileConflict,
                    format!("Un dossier s'appelle déjà « {name} »."),
                ));
            }
            if !replace {
                return Err(taken(name));
            }
            if existing.link && existing.kind == FileKind::File {
                target = tokio::fs::canonicalize(&target).await.map_err(|error| failure(&error, &target))?;
            }
            permissions = tokio::fs::metadata(&target).await.ok().map(|own| own.permissions());
        }
        let temporary = target.with_file_name(format!(".{}.vortex", uuid::Uuid::now_v7().simple()));
        let mut options = tokio::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        options.mode(if existing.is_some() { 0o600 } else { mode.unwrap_or(0o666) & 0o777 });
        #[cfg(not(unix))]
        let _ = mode;
        let file = options.open(&temporary).await.map_err(|error| failure(&error, &target))?;
        Ok(Incoming { file, target, temporary, permissions, replaces: existing.is_some() })
    }

    pub(super) async fn commit(incoming: Incoming, modified: Option<i64>) -> AppResult<()> {
        let Incoming { mut file, target, temporary, permissions, replaces } = incoming;
        let result = async {
            tokio::io::AsyncWriteExt::flush(&mut file).await?;
            let file = file.into_std().await;
            if let Some(time) = modified.and_then(|time| u64::try_from(time).ok()) {
                // La date est un confort : le contenu, lui, est arrivé.
                let _ = file.set_modified(UNIX_EPOCH + Duration::from_secs(time));
            }
            drop(file);
            if let Some(permissions) = permissions {
                tokio::fs::set_permissions(&temporary, permissions).await?;
            }
            if !replaces && tokio::fs::symlink_metadata(&target).await.is_ok() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            tokio::fs::rename(&temporary, &target).await
        }
        .await;
        if let Err(error) = result {
            let _ = tokio::fs::remove_file(&temporary).await;
            return Err(match error.kind() {
                io::ErrorKind::AlreadyExists => taken(file_name(&target)?),
                _ => failure(&error, &target),
            });
        }
        Ok(())
    }

    pub(super) async fn discard(incoming: Incoming) {
        drop(incoming.file);
        let _ = tokio::fs::remove_file(&incoming.temporary).await;
    }
}

pub(super) fn file_name(path: &Path) -> AppResult<&str> {
    path.file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| AppError::invalid("Le nom de cet élément n'est pas lisible."))
}

/// Pour un lien, nature et taille de sa cible.
fn entry(name: String, own: &Metadata, path: &Path) -> FileEntry {
    let link = own.is_symlink();
    let target = if link { fs::metadata(path).ok() } else { Some(own.clone()) };
    let kind = match &target {
        None => FileKind::BrokenLink,
        Some(target) if target.is_dir() => FileKind::Folder,
        Some(target) if target.is_file() => FileKind::File,
        Some(_) => FileKind::Other,
    };
    let seen = target.as_ref().unwrap_or(own);
    FileEntry {
        hidden: hidden(&name, own),
        name,
        kind,
        link,
        size: if kind == FileKind::File { seen.len() } else { 0 },
        modified: seen
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .and_then(|time| i64::try_from(time.as_secs()).ok()),
        mode: mode(seen),
    }
}

#[cfg(unix)]
fn mode(metadata: &Metadata) -> Option<u32> {
    Some(std::os::unix::fs::MetadataExt::mode(metadata) & 0o7777)
}

#[cfg(not(unix))]
fn mode(_: &Metadata) -> Option<u32> {
    None
}

#[cfg(windows)]
fn hidden(name: &str, metadata: &Metadata) -> bool {
    const HIDDEN: u32 = 0x2;
    name.starts_with('.') || std::os::windows::fs::MetadataExt::file_attributes(metadata) & HIDDEN != 0
}

#[cfg(not(windows))]
fn hidden(name: &str, _: &Metadata) -> bool {
    name.starts_with('.')
}

/// Disques branchés, en plus des dossiers courants que connaît `commands`.
pub fn volumes() -> Vec<LocalPlace> {
    let place = |path: PathBuf| LocalPlace {
        name: path.file_name().map_or_else(|| path.display().to_string(), |name| name.display().to_string()),
        path: path.display().to_string(),
    };
    if cfg!(windows) {
        return ('A'..='Z')
            .map(|letter| PathBuf::from(format!("{letter}:\\")))
            .filter(|path| path.exists())
            .map(place)
            .collect();
    }
    let root = if cfg!(target_os = "macos") { "/Volumes" } else { "/media" };
    let mut volumes: Vec<_> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|item| item.path())
        .filter(|path| path.is_dir())
        .map(place)
        .collect();
    volumes.sort_by(|a, b| a.name.cmp(&b.name));
    volumes
}
