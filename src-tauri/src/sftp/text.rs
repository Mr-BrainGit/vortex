//! Lecture et enregistrement d'un fichier texte ouvert dans l'éditeur.

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use ts_rs::TS;

use super::names::{name_of, remote_path};
use super::{FileKind, Remote};
use crate::error::{AppError, AppResult, ErrorCode};

const MAX_TEXT: u64 = 2 * 1024 * 1024;

/// Repère du contenu lu : il révèle une modification faite par quelqu'un d'autre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TextVersion {
    #[ts(type = "number")]
    pub size: u64,
    #[ts(type = "number | null")]
    pub modified: Option<i64>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct TextFile {
    pub text: String,
    /// Fins de ligne de Windows, rétablies à l'enregistrement.
    pub crlf: bool,
    pub version: TextVersion,
}

fn decode(bytes: Vec<u8>, name: &str) -> AppResult<(String, bool)> {
    let unreadable = || {
        AppError::invalid(format!("« {name} » n'est pas un fichier texte en UTF-8."))
            .action("Téléchargez-le pour l'ouvrir avec une autre application.")
    };
    if bytes.contains(&0) {
        return Err(unreadable());
    }
    let text = String::from_utf8(bytes).map_err(|_| unreadable())?;
    // Des fins de ligne mélangées sont laissées telles quelles.
    let lines = text.matches('\n').count();
    let crlf = lines > 0 && text.matches("\r\n").count() == lines && text.matches('\r').count() == lines;
    Ok((if crlf { text.replace("\r\n", "\n") } else { text }, crlf))
}

impl Remote {
    async fn version(&self, path: &str) -> AppResult<TextVersion> {
        let found = self.follow(path).await?;
        // Ouvrir un tube bloquerait jusqu'à ce que quelqu'un y écrive.
        if found.kind != FileKind::File {
            return Err(AppError::invalid(format!("« {} » n'est pas un fichier.", name_of(path))));
        }
        Ok(TextVersion { size: found.size, modified: found.modified })
    }

    pub async fn read_text(&self, path: &str) -> AppResult<TextFile> {
        let name = name_of(remote_path(path)?);
        let version = self.version(path).await?;
        let too_big = || {
            AppError::invalid(format!("« {name} » est trop gros pour être modifié ici (2 Mo au plus)."))
                .action("Téléchargez-le pour l'ouvrir avec une autre application.")
        };
        if version.size > MAX_TEXT {
            return Err(too_big());
        }
        let mut file = self.read(path).await?;
        let mut bytes = Vec::new();
        (&mut file).take(MAX_TEXT + 1).read_to_end(&mut bytes).await.map_err(|e| self.io_error(&e, path))?;
        let _ = file.close().await;
        if bytes.len() as u64 > MAX_TEXT {
            return Err(too_big());
        }
        let (text, crlf) = decode(bytes, name)?;
        Ok(TextFile { text, crlf, version })
    }

    /// `expected` : version lue. Sans elle, le contenu actuel est remplacé quel qu'il soit.
    pub async fn write_text(
        &self,
        path: &str,
        text: &str,
        crlf: bool,
        expected: Option<TextVersion>,
    ) -> AppResult<TextVersion> {
        remote_path(path)?;
        if let Some(expected) = expected
            && self.version(path).await? != expected
        {
            return Err(AppError::new(
                ErrorCode::FileConflict,
                format!("« {} » a été modifié sur le serveur depuis son ouverture.", name_of(path)),
            ));
        }
        let converted = if crlf { text.replace('\n', "\r\n") } else { text.to_owned() };
        let mut incoming = self.begin(path, None, true, true).await?;
        if let Err(error) = incoming.file.write_all(converted.as_bytes()).await {
            let error = self.io_error(&error, path);
            self.discard(incoming).await;
            return Err(error);
        }
        self.commit(incoming, None).await?;
        self.version(path).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_fins_de_ligne_sont_reconnues_sans_etre_devinees() {
        let read = |text: &str| decode(text.as_bytes().to_vec(), "f").unwrap();
        assert_eq!(read("a\r\nb\r\n"), ("a\nb\n".into(), true));
        assert_eq!(read("a\nb"), ("a\nb".into(), false));
        assert_eq!(read("a\r\nb\n"), ("a\r\nb\n".into(), false));
        assert_eq!(read(""), (String::new(), false));
        assert!(decode(vec![0x7f, b'E', b'L', b'F', 0], "f").is_err());
        assert!(decode(vec![0xe9], "f").is_err());
    }
}
