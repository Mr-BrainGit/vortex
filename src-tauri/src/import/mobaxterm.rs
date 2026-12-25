//! Exports MobaXterm (`.mxtsessions`) et `MobaXterm.ini`. Les sessions SSH, RDP et VNC sont reprises.
//! Le format n'est pas publié. Cette lecture suit une description communautaire :
//! https://gist.github.com/Ruzgfpegk/ab597838e4abbe8de30d7224afd062ea

use super::{draft, item, link_jump};
use crate::storage::{AuthMethod, ImportPreview, Protocol, SkippedEntry};

/// UTF-8 si le contenu est valide, sinon Windows-1252, le jeu de caractères de MobaXterm.
pub fn decode(bytes: &[u8]) -> String {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
        '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes
            .iter()
            .map(|&b| if (0x80..0xa0).contains(&b) { HIGH[usize::from(b) - 0x80] } else { char::from(b) })
            .collect(),
    }
}

fn unescape(value: &str) -> String {
    value
        .replace("__PTVIRG__", ";")
        .replace("__DBLQUO__", "\"")
        .replace("__PIPE__", "|")
        .replace("__PERCENT__", "%")
        .replace("_CurrentDrive_", "C")
}

/// `<default>` et `[nom]` désignent un identifiant enregistré dans MobaXterm, pas un utilisateur.
fn username(value: &str) -> Option<String> {
    let value = value.trim();
    let reference = value.is_empty() || value.starts_with('<') || value.starts_with('[');
    (!reference).then(|| value.to_owned())
}

/// Un nom de session peut contenir « = ». La valeur commence toujours par « # » ou « ; ».
fn split(line: &str) -> Option<(&str, &str)> {
    line.match_indices('=')
        .map(|(at, _)| (line[..at].trim(), line[at + 1..].trim_start()))
        .find(|(name, value)| !name.is_empty() && value.starts_with(['#', ';']))
}

pub fn parse(text: &str) -> ImportPreview {
    let mut preview = ImportPreview { source: "MobaXterm".to_owned(), ..Default::default() };
    let mut in_bookmarks = false;
    let mut folder: Vec<String> = Vec::new();
    let mut gateways = Vec::new();

    for (number, line) in text.lines().map(str::trim).enumerate() {
        if line.starts_with('[') && line.ends_with(']') {
            in_bookmarks = line.starts_with("[Bookmarks");
            folder.clear();
            continue;
        }
        if !in_bookmarks {
            continue;
        }
        if let Some(path) = line.strip_prefix("SubRep=") {
            folder = path.split('\\').map(str::trim).filter(|p| !p.is_empty()).map(str::to_owned).collect();
            continue;
        }
        let Some((name, value)) = split(line) else { continue };
        let fields: Vec<&str> = value.split('#').nth(2).unwrap_or_default().split('%').collect();
        let field = |index: usize| fields.get(index).copied().unwrap_or_default().trim();
        // Bureau à distance : seuls l'adresse et l'utilisateur ont une place connue.
        if let Some((protocol, port)) = match field(0) {
            "4" => Some((Protocol::Rdp, 3389)),
            "5" => Some((Protocol::Vnc, 5900)),
            _ => None,
        } {
            let mut connection = draft(name, field(1));
            (connection.protocol, connection.auth_method) = (protocol, AuthMethod::Password);
            connection.port = field(2).parse().unwrap_or(port);
            connection.username = username(field(3)).filter(|_| protocol == Protocol::Rdp);
            let mut entry = item(format!("moba:{number}"), connection);
            entry.folder_path.clone_from(&folder);
            entry.warnings = vec!["Un éventuel bastion SSH n'est pas repris.".to_owned()];
            preview.push(entry);
            continue;
        }
        if field(0) != "0" {
            preview.skipped.push(SkippedEntry {
                name: name.to_owned(),
                reason: "Ce type de session n'est pas encore pris en charge.".to_owned(),
            });
            continue;
        }
        let mut connection = draft(name, field(1));
        connection.port = field(2).parse().unwrap_or(22);
        connection.username = username(field(3));
        connection.options.startup_command = Some(unescape(field(7))).filter(|c| !c.is_empty());
        connection.description = value.split('#').nth(5).map(|c| c.replace("__DIEZE__", "#"));
        let mut warnings = Vec::new();
        let key = unescape(field(14));
        if !key.is_empty() {
            connection.auth_method = AuthMethod::Key;
            connection.options.key_path = Some(key);
        }
        if field(3).starts_with('[') {
            warnings.push("Identifiant enregistré dans MobaXterm, à ressaisir.".to_owned());
        }
        if !matches!(field(19), "" | "0") {
            warnings.push("Le proxy n'est pas repris.".to_owned());
        }
        let hosts: Vec<&str> = field(8).split("__PIPE__").filter(|h| !h.is_empty()).collect();
        if hosts.len() > 1 {
            warnings.push("Seul le dernier bastion de la chaîne est repris.".to_owned());
        }
        let last = |index: usize| field(index).rsplit("__PIPE__").next().unwrap_or_default().to_owned();
        let gateway =
            hosts.last().map(|host| ((*host).to_owned(), last(9).parse().unwrap_or(22), username(&last(10))));

        let before = preview.items.len();
        let mut entry = item(format!("moba:{number}"), connection);
        entry.folder_path.clone_from(&folder);
        entry.warnings = warnings;
        let id = entry.key.clone();
        preview.push(entry);
        if let Some(gateway) = gateway.filter(|_| preview.items.len() > before) {
            gateways.push((id, gateway));
        }
    }
    for (key, (host, port, user)) in gateways {
        if let Some(index) = preview.items.iter().position(|i| i.key == key) {
            link_jump(&mut preview, index, &host, port, user);
        }
    }
    preview
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPORT: &str = "[Bookmarks]\r
SubRep=\r
ImgNum=42\r
Deck=#109#0%192.0.2.40%2222%deck%%0%0%%%%%0%0%0%%%-1%0%0%0%%1080%%0%0%1%#MobaFont%10%0#0# #-1\r
[Bookmarks_1]\r
SubRep=PROD\\Web\r
ImgNum=41\r
a=b= ; logout#109#0%web%22%<default>%%-1%-1%cd /srv __PTVIRG__ ls%bastion%2200%ops%0%0%0%_CurrentDrive_:\\cles\\web.ppk%%-1%0%0%0%%1080#x#0#Frontal __DIEZE__1#-1\r
Bureau=#91#4%192.0.2.50%3389%admin#x\r
Vieux=#98#1%192.0.2.60%23%%#x\r
[Misc]\r
Autre=#109#0%ignore%22%x\r
";

    #[test]
    fn les_sessions_ssh_les_dossiers_et_le_bastion_sont_repris() {
        let preview = parse(EXPORT);
        let names: Vec<_> = preview.items.iter().map(|i| i.connection.name.as_str()).collect();
        assert_eq!(names, ["Deck", "a=b", "Bureau", "Bastion bastion"]);
        assert_eq!(preview.items[0].connection.port, 2222);

        let web = &preview.items[1];
        assert_eq!(web.folder_path, ["PROD", "Web"]);
        assert_eq!(web.connection.username, None);
        assert_eq!(web.connection.options.startup_command.as_deref(), Some("cd /srv ; ls"));
        assert_eq!(web.connection.options.key_path.as_deref(), Some(r"C:\cles\web.ppk"));
        assert_eq!(web.connection.description.as_deref(), Some("Frontal #1"));
        assert_eq!(web.jump_key.as_ref(), Some(&preview.items[3].key));
        assert_eq!(preview.items[3].connection.port, 2200);
        assert_eq!(preview.items[3].connection.username.as_deref(), Some("ops"));
        assert_eq!(preview.skipped[0].name, "Vieux");
        assert_eq!(preview.skipped.len(), 1);
        let desktop = &preview.items[2].connection;
        assert_eq!((desktop.protocol, desktop.port), (Protocol::Rdp, 3389));
        assert_eq!(desktop.username.as_deref(), Some("admin"));
    }

    #[test]
    fn le_jeu_de_caracteres_windows_est_lu() {
        assert_eq!(decode(b"Pr\xe9prod \x80"), "Préprod €");
        assert_eq!(decode("Préprod €".as_bytes()), "Préprod €");
    }

    #[test]
    fn un_export_abime_ne_fait_rien_planter() {
        let sample = "[Bookmarks_1]\nSubRep=Prod\\Web\nweb=#109#0%web.exemple%22%deploy%%-1%-1%%jump.exemple%22%x%0%0%";
        crate::hostile::feed(sample, |text| drop(parse(&decode(text.as_bytes()))));
    }
}
