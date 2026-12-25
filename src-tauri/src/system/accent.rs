//! Couleur d'accent choisie dans les réglages du système.

#[cfg(target_os = "macos")]
pub fn current() -> Option<String> {
    use objc2_app_kit::{NSColor, NSColorSpace};

    let color = NSColor::controlAccentColor().colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    Some(hex(color.redComponent(), color.greenComponent(), color.blueComponent()))
}

#[cfg(target_os = "windows")]
pub fn current() -> Option<String> {
    use windows::UI::ViewManagement::{UIColorType, UISettings};

    let color = UISettings::new().ok()?.GetColorValue(UIColorType::Accent).ok()?;
    Some(format!("#{:02x}{:02x}{:02x}", color.R, color.G, color.B))
}

/// Pas de réglage commun aux bureaux Linux : l'interface garde son accent par défaut.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn current() -> Option<String> {
    None
}

#[cfg(target_os = "macos")]
fn hex(red: f64, green: f64, blue: f64) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", byte(red), byte(green), byte(blue))
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    #[test]
    fn la_couleur_est_en_hexadecimal() {
        assert_eq!(super::hex(0.0, 0.5, 1.2), "#0080ff");
    }
}
