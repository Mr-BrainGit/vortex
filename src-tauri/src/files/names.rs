//! Noms et chemins. Un serveur malveillant peut annoncer un fichier nommé `../../.zshrc` :
//! aucun nom reçu ne sert avant d'être passé par ici.

use crate::error::{AppError, AppResult, ErrorCode};

const MAX_PATH: usize = 4096;

fn refused(name: &str, reason: &str) -> AppError {
    let shown: String = name.chars().filter(|c| !c.is_control()).take(80).collect();
    AppError::new(ErrorCode::InvalidInput, format!("Le nom « {shown} » {reason}"))
}

/// Un nom seul, sans dossier.
pub fn remote_name(name: &str) -> AppResult<&str> {
    if name.is_empty() || matches!(name, "." | "..") || name.len() > 255 {
        return Err(refused(name, "n'est pas un nom de fichier valable."));
    }
    if name.contains(['/', '\0']) {
        return Err(refused(name, "contient un caractère interdit."));
    }
    if name.contains('\u{fffd}') {
        return Err(refused(name, "n'est pas écrit en UTF-8. Vortex ne peut pas agir dessus."));
    }
    Ok(name)
}

/// Nom utilisable sur cette machine.
pub fn local_name(name: &str) -> AppResult<&str> {
    let name = remote_name(name)?;
    if cfg!(windows) { windows_name(name) } else { Ok(name) }
}

fn windows_name(name: &str) -> AppResult<&str> {
    if name.contains(['<', '>', ':', '"', '\\', '|', '?', '*'])
        || name.chars().any(char::is_control)
        || name.ends_with(['.', ' '])
    {
        return Err(refused(name, "contient un caractère que Windows n'accepte pas."));
    }
    let stem = name.split('.').next().unwrap_or(name).trim_end().to_ascii_uppercase();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix).is_some_and(|rest| {
            matches!(rest, "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
        })
    };
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || numbered("COM")
        || numbered("LPT")
    {
        return Err(refused(name, "est réservé par Windows."));
    }
    Ok(name)
}

/// Chemin absolu sur un serveur.
pub fn remote_path(path: &str) -> AppResult<&str> {
    if !path.starts_with('/') || path.len() > MAX_PATH || path.contains('\0') {
        return Err(AppError::invalid("Ce chemin n'est pas valable sur le serveur."));
    }
    if path.contains('\u{fffd}') {
        return Err(refused(name_of(path), "n'est pas écrit en UTF-8. Vortex ne peut pas agir dessus."));
    }
    Ok(path)
}

pub fn join(folder: &str, name: &str) -> String {
    if folder.ends_with('/') { format!("{folder}{name}") } else { format!("{folder}/{name}") }
}

/// Dossier qui contient `path`. `None` pour la racine.
pub fn parent(path: &str) -> Option<&str> {
    let path = path.trim_end_matches('/');
    let index = path.rfind('/')?;
    Some(if index == 0 { "/" } else { &path[..index] })
}

pub fn name_of(path: &str) -> &str {
    let path = path.trim_end_matches('/');
    path.rsplit('/').next().unwrap_or(path)
}

/// `rapport.txt`, puis `rapport 2.txt`, `rapport 3.txt`…
pub fn numbered(name: &str, number: u32) -> String {
    match name.rfind('.').filter(|index| *index > 0) {
        Some(index) => {
            // `archive.tar.gz` garde ses deux extensions.
            let index = name[..index].strip_suffix(".tar").map_or(index, |stem| stem.len());
            format!("{} {number}{}", &name[..index], &name[index..])
        }
        None => format!("{name} {number}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_nom_recu_ne_sort_jamais_de_son_dossier() {
        for name in ["", ".", "..", "../x", "a/b", "/etc/passwd", "a\0b", "caf\u{fffd}"] {
            assert!(remote_name(name).is_err(), "{name:?}");
            assert!(local_name(name).is_err(), "{name:?}");
        }
        for name in ["a", ".env", "a..b", "été 2026.txt", "...", "a\\b"] {
            assert!(remote_name(name).is_ok(), "{name:?}");
        }
    }

    #[test]
    fn windows_refuse_ses_noms_reserves() {
        for name in ["a:b", "..\\x", "nul", "COM1.txt", "fin.", "fin ", "a?"] {
            assert!(windows_name(name).is_err(), "{name:?}");
        }
        assert!(windows_name("COM¹.txt").is_err());
        for name in ["console.txt", "com10", "a.b"] {
            assert!(windows_name(name).is_ok(), "{name:?}");
        }
    }

    #[test]
    fn les_chemins_se_composent() {
        assert_eq!((join("/", "a"), join("/srv", "a")), ("/a".into(), "/srv/a".into()));
        assert_eq!((parent("/srv/a"), parent("/srv"), parent("/")), (Some("/srv"), Some("/"), None));
        assert_eq!((name_of("/srv/a"), name_of("/srv/a/")), ("a", "a"));
        assert!(remote_path("srv").is_err());
        assert_eq!(numbered("rapport.txt", 2), "rapport 2.txt");
        assert_eq!(numbered("a.tar.gz", 3), "a 3.tar.gz");
        assert_eq!((numbered(".env", 2), numbered("dist", 2)), (".env 2".into(), "dist 2".into()));
    }

    #[test]
    fn un_nom_hostile_ne_fait_rien_planter() {
        crate::hostile::feed("/srv/../archive.tar.gz", |text| {
            let _ = (windows_name(text), remote_name(text), remote_path(text));
            let _ = (numbered(text, 2), parent(text), name_of(text));
        });
    }
}
