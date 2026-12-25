//! Lecture des listes de fichiers d'un serveur FTP : MLSD et MLST (RFC 3659), ou LIST, sans format officiel.

use std::time::UNIX_EPOCH;

use suppaftp::list::{ListParser, PosixPexQuery};
use time::{Date, Month, PrimitiveDateTime, Time};

use super::{FileEntry, FileKind};

/// `None` pour une ligne illisible, et pour les dossiers « . » et « .. ».
pub fn machine(line: &str) -> Option<FileEntry> {
    let (facts, name) =
        line.trim_start_matches(' ').split_once("; ").or_else(|| Some(("", line.strip_prefix(' ')?)))?;
    let mut entry = blank(name)?;
    for fact in facts.split(';') {
        let Some((key, value)) = fact.split_once('=') else { continue };
        match key.to_ascii_lowercase().as_str() {
            "type" => match value.to_ascii_lowercase().as_str() {
                "file" => entry.kind = FileKind::File,
                "dir" => entry.kind = FileKind::Folder,
                "cdir" | "pdir" => return None,
                other if other.contains("link") => (entry.kind, entry.link) = (FileKind::BrokenLink, true),
                _ => entry.kind = FileKind::Other,
            },
            "size" => entry.size = value.parse().unwrap_or(0),
            "modify" => entry.modified = moment(value),
            "unix.mode" => entry.mode = u32::from_str_radix(value, 8).ok().map(|mode| mode & 0o7777),
            _ => {}
        }
    }
    Some(entry)
}

/// Description d'un seul élément. Le nom demandé remplace celui de la réponse, parfois un chemin complet.
pub fn described(line: &str, name: &str) -> Option<FileEntry> {
    let facts = line.trim_start().split_once("; ").map_or(line.trim_start(), |(facts, _)| facts);
    machine(&format!("{}; {name}", facts.trim_end_matches(';').replace("type=cdir", "type=dir")))
}

fn blank(name: &str) -> Option<FileEntry> {
    if name.is_empty() || matches!(name, "." | "..") || name.contains(['/', '\0', '\r', '\n']) {
        return None;
    }
    Some(FileEntry {
        name: name.to_owned(),
        kind: FileKind::File,
        link: false,
        hidden: name.starts_with('.'),
        size: 0,
        modified: None,
        mode: None,
    })
}

/// `AAAAMMJJhhmmss`, en temps universel.
fn moment(text: &str) -> Option<i64> {
    let digits = text.split('.').next().filter(|t| t.len() == 14 && t.bytes().all(|b| b.is_ascii_digit()))?;
    let part = |from: usize, to: usize| digits[from..to].parse::<u8>().ok();
    let month = Month::try_from(part(4, 6)?).ok()?;
    let date = Date::from_calendar_date(digits[..4].parse().ok()?, month, part(6, 8)?).ok()?;
    let time = Time::from_hms(part(8, 10)?, part(10, 12)?, part(12, 14)?).ok()?;
    Some(PrimitiveDateTime::new(date, time).assume_utc().unix_timestamp())
}

/// Ligne de `LIST`, comme `ls -l` ou comme `dir`.
pub fn human(line: &str) -> Option<FileEntry> {
    let posix = ListParser::parse_posix(line);
    let has_mode = posix.is_ok();
    let file = posix.or_else(|_| ListParser::parse_dos(line)).ok()?;
    let mut entry = blank(file.name())?;
    entry.link = file.is_symlink();
    entry.kind = if entry.link {
        FileKind::BrokenLink
    } else if file.is_directory() {
        FileKind::Folder
    } else if has_mode && !line.starts_with('-') {
        FileKind::Other
    } else {
        FileKind::File
    };
    entry.size = file.size() as u64;
    entry.modified =
        file.modified().duration_since(UNIX_EPOCH).ok().and_then(|age| i64::try_from(age.as_secs()).ok());
    if has_mode && !entry.link {
        let digits = [PosixPexQuery::Owner, PosixPexQuery::Group, PosixPexQuery::Others].map(|who| {
            u32::from(file.can_read(who)) * 4
                + u32::from(file.can_write(who)) * 2
                + u32::from(file.can_execute(who))
        });
        entry.mode = Some(digits.into_iter().fold(0, |mode, digit| mode * 8 + digit));
    }
    Some(entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_listes_modernes_sont_lues() {
        let file = machine("type=file;size=12;modify=20261225173000;UNIX.mode=0640; été ; 1.txt").unwrap();
        assert_eq!((file.name.as_str(), file.size, file.mode), ("été ; 1.txt", 12, Some(0o640)));
        assert_eq!(file.modified, Some(1_798_219_800));
        assert_eq!(machine("Type=dir;Perm=el; www").unwrap().kind, FileKind::Folder);
        let link = machine("type=OS.unix=slink:/etc;modify=20260101000000; lien").unwrap();
        assert!(link.link && link.kind == FileKind::BrokenLink);
        assert!(machine("type=cdir; .").is_none() && machine("type=pdir; ..").is_none());
        assert!(machine("type=file; ../../.zshrc").is_none());
        assert_eq!(described(" type=dir;modify=20260101000000; /srv/www", "www").unwrap().name, "www");
    }

    #[test]
    fn les_listes_d_unix_et_de_windows_sont_lues() {
        let file = human("-rw-r-----   1 ftp  ftp      1024 Jan 02  2025 mon rapport.txt").unwrap();
        assert_eq!((file.name.as_str(), file.size, file.mode), ("mon rapport.txt", 1024, Some(0o640)));
        let link = human("lrwxrwxrwx 1 0 0 11 Jan 02 2025 www -> /srv/www").unwrap();
        assert_eq!((link.name.as_str(), link.link), ("www", true));
        assert_eq!(human("drwxr-xr-x 2 0 0 4096 Jan 02 2025 docs").unwrap().kind, FileKind::Folder);
        let folder = human("04-08-24  03:09PM       <DIR>          docs").unwrap();
        assert_eq!((folder.kind, folder.mode), (FileKind::Folder, None));
        assert!(human("total 12").is_none());
    }

    #[test]
    fn une_liste_hostile_ne_fait_rien_planter() {
        crate::hostile::feed("type=file;size=12;modify=20261225173000;UNIX.mode=0640; a.txt", |line| {
            let (found, _) = (machine(line), described(line, "a"));
            assert!(found.is_none_or(|entry| !entry.name.contains('/')));
        });
        crate::hostile::feed("-rw-r--r-- 1 ftp ftp 1024 Jan 02 2025 a -> b", |line| drop(human(line)));
    }
}
