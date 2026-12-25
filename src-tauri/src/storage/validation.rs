//! Règles de saisie. Elles s'appliquent aussi aux fichiers importés.

use super::SerialOptions;
use crate::error::{AppError, AppResult};

#[derive(Clone, Copy)]
pub enum Text {
    /// Une seule ligne, longueur maximale en caractères.
    Line(usize),
    /// Plusieurs lignes acceptées.
    Block(usize),
}

pub fn required(value: &str, label: &str, kind: Text) -> AppResult<String> {
    optional(Some(value), label, kind)?.ok_or_else(|| AppError::invalid(format!("{label} est obligatoire.")))
}

pub fn optional(value: Option<&str>, label: &str, kind: Text) -> AppResult<Option<String>> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else { return Ok(None) };
    let (max, block) = match kind {
        Text::Line(max) => (max, false),
        Text::Block(max) => (max, true),
    };
    if value.chars().count() > max {
        return Err(AppError::invalid(format!("{label} dépasse {max} caractères.")));
    }
    if value.chars().any(|c| c.is_control() && !(block && matches!(c, '\n' | '\t'))) {
        return Err(AppError::invalid(format!("{label} contient un caractère non autorisé.")));
    }
    Ok(Some(value.to_owned()))
}

/// Nom d'hôte, IPv4 ou IPv6, avec ou sans crochets. Un tiret initial passerait pour une option.
pub fn host(value: &str) -> AppResult<String> {
    let value = required(value, "L'hôte", Text::Line(253))?;
    let bare = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')).unwrap_or(&value);
    let valid = bare.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '%'));
    if bare.is_empty() || bare.starts_with('-') || !valid {
        return Err(AppError::invalid("L'hôte n'est pas valide.")
            .action("Saisissez un nom ou une adresse IP, sans protocole, utilisateur ni port."));
    }
    // Avec un seul « : », il s'agit d'un port collé à l'hôte et non d'une adresse IPv6.
    if bare.matches(':').count() == 1 {
        return Err(AppError::invalid("Indiquez le port dans son propre champ."));
    }
    Ok(bare.to_owned())
}

/// Port série : `/dev/…` sous macOS et Linux, `COM3` sous Windows. Aucun autre fichier n'est accepté.
pub fn serial_port(value: &str) -> AppResult<String> {
    let value = required(value, "Le port série", Text::Line(200))?;
    let named = |name: &str| {
        !name.is_empty()
            && name.split('/').all(|part| !matches!(part, "" | "." | ".."))
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '-' | '_' | ':' | '+'))
    };
    let windows = value
        .strip_prefix("COM")
        .is_some_and(|number| (1..=3).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit()));
    if windows || value.strip_prefix("/dev/").is_some_and(named) {
        return Ok(value);
    }
    Err(AppError::invalid("Ce port série n'est pas valide.")
        .action("Choisissez-le dans la liste, ou saisissez un nom comme /dev/ttyUSB0 ou COM3."))
}

pub fn serial(options: &SerialOptions) -> AppResult<()> {
    if !(50..=4_000_000).contains(&options.baud_rate) {
        return Err(AppError::invalid("La vitesse doit être comprise entre 50 et 4 000 000 bauds."));
    }
    if !(5..=8).contains(&options.data_bits) || !(1..=2).contains(&options.stop_bits) {
        return Err(AppError::invalid("Le format de la ligne série n'est pas valide."));
    }
    Ok(())
}

pub fn username(value: Option<&str>) -> AppResult<Option<String>> {
    let value = optional(value, "L'utilisateur", Text::Line(255))?;
    if value
        .as_deref()
        .is_some_and(|v| v.starts_with('-') || v.contains(|c: char| c.is_whitespace() && c != ' '))
    {
        return Err(AppError::invalid("L'utilisateur n'est pas valide."));
    }
    Ok(value)
}

/// Sans doublon, même si la casse change.
pub fn tags(values: &[String]) -> AppResult<Vec<String>> {
    let mut tags: Vec<String> = Vec::new();
    for value in values {
        let Some(tag) = optional(Some(value), "Un tag", Text::Line(40))? else { continue };
        if !tags.iter().any(|known| known.to_lowercase() == tag.to_lowercase()) {
            tags.push(tag);
        }
    }
    if tags.len() > 20 {
        return Err(AppError::invalid("Une connexion accepte 20 tags au maximum."));
    }
    Ok(tags)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_hotes_usuels_sont_acceptes() {
        for (given, kept) in [
            ("web-01", "web-01"),
            (" 192.0.2.4 ", "192.0.2.4"),
            ("[2001:db8::1]", "2001:db8::1"),
            ("fe80::1%en0", "fe80::1%en0"),
            ("café.example", "café.example"),
        ] {
            assert_eq!(host(given).unwrap(), kept);
        }
    }

    #[test]
    fn seul_un_port_serie_peut_etre_ouvert() {
        for value in ["/dev/ttyUSB0", "/dev/cu.usbserial-1420", "/dev/serial/by-id/usb-FTDI_A:1-if00", "COM3"]
        {
            assert_eq!(serial_port(value).unwrap(), value);
        }
        for value in
            ["/etc/passwd", "/dev/", "/dev/../etc/passwd", "/dev//x", "COM", "COM3a", "dev/tty", "/dev/a b"]
        {
            assert!(serial_port(value).is_err(), "{value}");
        }
    }

    #[test]
    fn les_hotes_dangereux_ou_ambigus_sont_refuses() {
        for value in
            ["", "-oProxyCommand=x", "a b", "a;b", "$(id)", "ssh://h", "root@h", "h:22", "a\nb", "[]"]
        {
            assert!(host(value).is_err(), "{value:?}");
        }
    }

    #[test]
    fn un_utilisateur_ne_peut_pas_passer_pour_une_option() {
        assert!(username(Some("-l")).is_err());
        assert_eq!(username(Some(r"DOMAINE\jean")).unwrap().unwrap(), r"DOMAINE\jean");
        assert!(username(Some("a\tb")).is_err());
        // Un compte Windows peut contenir une espace.
        assert_eq!(username(Some("Jean Petit")).unwrap().unwrap(), "Jean Petit");
        assert_eq!(username(Some("  ")).unwrap(), None);
    }

    #[test]
    fn seule_la_description_accepte_plusieurs_lignes() {
        assert!(optional(Some("a\nb"), "x", Text::Line(9)).is_err());
        assert!(optional(Some("a\nb"), "x", Text::Block(9)).is_ok());
        assert!(optional(Some("a\u{1b}[31m"), "x", Text::Block(9)).is_err());
    }
}
