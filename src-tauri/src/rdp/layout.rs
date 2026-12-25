//! Disposition de clavier annoncée au serveur, déduite de la langue du système. Les caractères partent tels
//! quels ; elle sert aux raccourcis, et aux serveurs comme xrdp qui n'acceptent que les caractères de la
//! disposition annoncée.

use ironrdp::input::Scancode;

/// Touches d'un clavier américain, dans l'ordre de leurs positions.
const AMERICAN: [(u8, &str); 4] =
    [(0x02, "1234567890-="), (0x10, "qwertyuiop[]"), (0x1e, "asdfghjkl;'`"), (0x2b, "\\zxcvbnm,./")];
/// Ailleurs, seuls les chiffres et les lettres ont une place sûre.
const QWERTY: [(u8, &str); 4] =
    [(0x02, "1234567890"), (0x10, "qwertyuiop"), (0x1e, "asdfghjkl"), (0x2c, "zxcvbnm")];
const QWERTZ: [(u8, &str); 4] =
    [(0x02, "1234567890"), (0x10, "qwertzuiop"), (0x1e, "asdfghjkl"), (0x2c, "yxcvbnm")];
const AZERTY: [(u8, &str); 4] =
    [(0x02, "1234567890"), (0x10, "azertyuiop"), (0x1e, "qsdfghjklm"), (0x2c, "wxcvbn")];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    /// Numéro que Windows donne à la disposition.
    pub code: u32,
    rows: &'static [(u8, &'static str); 4],
}

impl Default for Layout {
    fn default() -> Self {
        Self { code: 0x409, rows: &AMERICAN }
    }
}

impl Layout {
    pub fn of_system() -> Self {
        sys_locale::get_locale().map_or_else(Self::default, |locale| Self::of(&locale))
    }

    fn of(locale: &str) -> Self {
        let mut parts = locale.split(['-', '_', '.']);
        let language = parts.next().unwrap_or_default().to_lowercase();
        let region = locale.split(['-', '_', '.']).skip(1).find(|part| part.len() == 2).unwrap_or_default();
        let (code, rows) = match (language.as_str(), region.to_uppercase().as_str()) {
            ("fr", "CH") => (0x100c, &QWERTZ),
            ("fr", "CA") => (0x1009, &QWERTY),
            ("fr", "BE") => (0x080c, &AZERTY),
            ("nl", "BE") => (0x0813, &AZERTY),
            ("fr", _) => (0x040c, &AZERTY),
            ("de", "CH") => (0x0807, &QWERTZ),
            ("de", _) => (0x0407, &QWERTZ),
            ("en", "GB") => (0x0809, &QWERTY),
            ("es", "ES") => (0x040a, &QWERTY),
            ("es", _) => (0x080a, &QWERTY),
            ("it", _) => (0x0410, &QWERTY),
            ("pt", "BR") => (0x0416, &QWERTY),
            ("pt", _) => (0x0816, &QWERTY),
            ("sv", _) => (0x041d, &QWERTY),
            ("da", _) => (0x0406, &QWERTY),
            ("nb" | "no", _) => (0x0414, &QWERTY),
            ("fi", _) => (0x040b, &QWERTY),
            _ => return Self::default(),
        };
        Self { code, rows }
    }

    /// Position de `character`, si elle est sûre.
    pub fn position(self, character: char) -> Option<Scancode> {
        let character = character.to_ascii_lowercase();
        if character == ' ' {
            return Some(Scancode::from_u8(false, 0x39));
        }
        self.rows.iter().find_map(|(first, row)| {
            let index = row.chars().position(|other| other == character)?;
            Some(Scancode::from_u8(false, first + u8::try_from(index).ok()?))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(locale: &str, expected: &[(char, u8)]) {
        for &(character, code) in expected {
            let found = Layout::of(locale).position(character);
            assert_eq!(found, Some(Scancode::from_u8(false, code)), "{locale} {character}");
        }
    }

    #[test]
    fn chaque_lettre_a_sa_place() {
        let american = [('1', 0x02), ('=', 0x0d), ('q', 0x10), ('A', 0x1e), ('`', 0x29), ('\\', 0x2b)];
        places("en-US", &american);
        places("en-US", &[('z', 0x2c), ('/', 0x35), (' ', 0x39)]);
        places("fr-FR", &[('a', 0x10), ('q', 0x1e), ('m', 0x27), ('w', 0x2c), ('v', 0x2f), ('1', 0x02)]);
        places("de-DE", &[('z', 0x15), ('y', 0x2c)]);
        assert_eq!(Layout::of("fr-FR").position(';'), None);
    }

    #[test]
    fn la_langue_du_systeme_donne_la_disposition() {
        for (locale, code) in [
            ("fr", 0x040c),
            ("fr_FR.UTF-8", 0x040c),
            ("fr-CI", 0x040c),
            ("fr-CH", 0x100c),
            ("zh-Hans-CN", 0x0409),
            ("", 0x0409),
        ] {
            assert_eq!(Layout::of(locale).code, code, "{locale}");
        }
    }
}
