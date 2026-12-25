//! Règles de saisie. Elles s'appliquent aussi aux fichiers importés.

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

pub fn username(value: Option<&str>) -> AppResult<Option<String>> {
    let value = optional(value, "L'utilisateur", Text::Line(255))?;
    if value.as_deref().is_some_and(|v| v.starts_with('-') || v.contains(char::is_whitespace)) {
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
        assert_eq!(username(Some("  ")).unwrap(), None);
    }

    #[test]
    fn seule_la_description_accepte_plusieurs_lignes() {
        assert!(optional(Some("a\nb"), "x", Text::Line(9)).is_err());
        assert!(optional(Some("a\nb"), "x", Text::Block(9)).is_ok());
        assert!(optional(Some("a\u{1b}[31m"), "x", Text::Block(9)).is_err());
    }
}
