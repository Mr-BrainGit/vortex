//! Disposition du clavier branché ici, sous le numéro que Windows lui donne. La langue du système n'en dit rien :
//! un Mac en français peut avoir un clavier QWERTY.

use std::process::{Command, Stdio};

/// `None` si elle est inconnue. Peut attendre un court programme du système.
pub fn layout() -> Option<u32> {
    if cfg!(target_os = "macos") {
        let name = read(
            "/usr/bin/defaults",
            &["read", "com.apple.HIToolbox", "AppleCurrentKeyboardLayoutInputSourceID"],
        )?;
        return of_mac(name.trim());
    }
    #[cfg(windows)]
    return of_registry();
    #[cfg(not(windows))]
    {
        // Le premier répond pour la session ouverte, le second pour tout l'ordinateur.
        read("setxkbmap", &["-query"])
            .and_then(|text| of_xkb(&text))
            .or_else(|| of_xkb(&std::fs::read_to_string("/etc/default/keyboard").ok()?))
    }
}

fn read(program: &str, arguments: &[&str]) -> Option<String> {
    let output = Command::new(program).args(arguments).stdin(Stdio::null()).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Nom d'une disposition de macOS, comme « com.apple.keylayout.ABC ».
fn of_mac(name: &str) -> Option<u32> {
    Some(match name.strip_prefix("com.apple.keylayout.")? {
        "ABC" | "US" | "USExtended" | "ABC-India" | "Australian" | "Canadian" => 0x0409,
        "USInternational-PC" => 0x0002_0409,
        "Dvorak" => 0x0001_0409,
        "British" | "British-PC" => 0x0809,
        "Irish" | "IrishExtended" => 0x1809,
        "ABC-AZERTY" | "French" | "French-PC" | "French-numerical" => 0x040c,
        "Belgian" => 0x080c,
        "Canadian-CSA" => 0x0001_1009,
        "CanadianFrench-PC" => 0x1009,
        "SwissFrench" => 0x100c,
        "SwissGerman" => 0x0807,
        "ABC-QWERTZ" | "German" | "German-DIN-2137" | "Austrian" => 0x0407,
        "Spanish" | "Spanish-ISO" => 0x040a,
        "LatinAmerican" => 0x080a,
        "Italian" | "Italian-Pro" => 0x0410,
        "Brazilian" | "Brazilian-Pro" | "Brazilian-ABNT2" => 0x0416,
        "Portuguese" => 0x0816,
        "Swedish" | "Swedish-Pro" => 0x041d,
        "Danish" => 0x0406,
        "Norwegian" | "NorwegianExtended" => 0x0414,
        "Finnish" | "FinnishExtended" => 0x040b,
        "Dutch" => 0x0413,
        _ => return None,
    })
}

/// Réponse de `setxkbmap -query`, ou fichier `/etc/default/keyboard`. Seule la première disposition compte.
#[cfg(any(not(windows), test))]
fn of_xkb(text: &str) -> Option<u32> {
    let value = |names: [&str; 2]| {
        text.lines().find_map(|line| {
            let (name, value) = line.split_once([':', '='])?;
            let first = value.split(',').next()?.trim().trim_matches('"');
            names.contains(&name.trim()).then_some(first)
        })
    };
    let variant = value(["variant", "XKBVARIANT"]).unwrap_or_default();
    Some(match (value(["layout", "XKBLAYOUT"])?, variant) {
        ("us", "intl" | "altgr-intl" | "alt-intl") => 0x0002_0409,
        ("us", "dvorak") => 0x0001_0409,
        ("us", "" | "euro") => 0x0409,
        ("gb", "") => 0x0809,
        ("fr", "" | "oss" | "latin9" | "azerty" | "nodeadkeys" | "oss_nodeadkeys") => 0x040c,
        ("be", _) => 0x080c,
        ("ca", "" | "fr") => 0x1009,
        ("ca", "multix") => 0x0001_1009,
        ("ca", "eng") => 0x0409,
        ("ch", "fr" | "fr_nodeadkeys") => 0x100c,
        ("ch", _) => 0x0807,
        ("de", "" | "nodeadkeys") => 0x0407,
        ("es", "" | "nodeadkeys") => 0x040a,
        ("latam", _) => 0x080a,
        ("it", _) => 0x0410,
        ("br", "" | "abnt2") => 0x0416,
        ("pt", "" | "nodeadkeys") => 0x0816,
        ("se", "" | "nodeadkeys") => 0x041d,
        ("dk", "" | "nodeadkeys") => 0x0406,
        ("no", "" | "nodeadkeys") => 0x0414,
        ("fi", _) => 0x040b,
        ("nl", _) => 0x0413,
        _ => return None,
    })
}

#[cfg(windows)]
fn of_registry() -> Option<u32> {
    let user = windows_registry::CURRENT_USER;
    let first = user.open(r"Keyboard Layout\Preload").ok()?.get_string("1").ok()?;
    let other = user.open(r"Keyboard Layout\Substitutes").ok().and_then(|key| key.get_string(&first).ok());
    of_windows(&first, other.as_deref())
}

/// Windows range la langue d'abord. Un clavier d'un autre pays y est noté comme un remplacement.
#[cfg(any(windows, test))]
fn of_windows(first: &str, other: Option<&str>) -> Option<u32> {
    let code = u32::from_str_radix(other.unwrap_or(first), 16).ok()?;
    // « d001… » numérote les langues, pas les claviers.
    Some(if code >> 28 == 0xd { code & 0xffff } else { code })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_clavier_compte_et_non_la_langue() {
        assert_eq!(of_mac("com.apple.keylayout.ABC"), Some(0x0409));
        assert_eq!(of_mac("com.apple.keylayout.French"), Some(0x040c));
        assert_eq!(of_mac("com.apple.keylayout.Tibetan-Wylie"), None);
        assert_eq!(of_mac("org.exemple.bepo"), None);
        // Windows en français avec un clavier américain.
        assert_eq!(of_windows("0000040c", Some("00000409")), Some(0x0409));
        assert_eq!(of_windows("0000040c", None), Some(0x040c));
        assert_eq!(of_windows("d0010409", None), Some(0x0409));
        assert_eq!(of_windows("", None), None);
    }

    #[test]
    fn linux_donne_la_premiere_disposition() {
        let session = "rules:      evdev\nmodel:      pc105\nlayout:     us,fr\nvariant:    ,oss\n";
        assert_eq!(of_xkb(session), Some(0x0409));
        assert_eq!(of_xkb("XKBMODEL=\"pc105\"\nXKBLAYOUT=\"fr\"\nXKBVARIANT=\"\"\n"), Some(0x040c));
        assert_eq!(of_xkb("layout: ch\nvariant: fr\n"), Some(0x100c));
        assert_eq!(of_xkb("layout: fr\nvariant: bepo\n"), None);
        assert_eq!(of_xkb(""), None);
    }
}
