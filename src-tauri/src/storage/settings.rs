use rusqlite::params;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use ts_rs::TS;

use super::{Database, now};
use crate::error::{AppError, AppResult};

pub const SIDEBAR_WIDTH: std::ops::RangeInclusive<u16> = 200..=360;
pub const TERMINAL_FONT_SIZE: std::ops::RangeInclusive<u16> = 9..=28;
pub const TERMINAL_SCROLLBACK: std::ops::RangeInclusive<u32> = 100..=100_000;
pub const VAULT_LOCK_MINUTES: std::ops::RangeInclusive<u16> = 1..=240;
pub const CLIPBOARD_SECONDS: std::ops::RangeInclusive<u16> = 10..=300;
pub const LOG_RETENTION_DAYS: std::ops::RangeInclusive<u16> = 1..=90;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ThemePreference {
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum LogLevel {
    Off,
    Error,
    Info,
    Debug,
}

/// Toutes sombres, quel que soit le thème de l'application. Hors `Vortex`, elles viennent de palettes publiées sous licence MIT.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum TerminalTheme {
    Vortex,
    SolarizedDark,
    Nord,
    Dracula,
}

/// `Auto` choisit WebGL, sauf sous Linux où il peut ralentir sans signaler d'erreur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum TerminalRenderer {
    Auto,
    Webgl,
    Dom,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AppSettings {
    pub theme: ThemePreference,
    pub sidebar_collapsed: bool,
    pub sidebar_width: u16,
    pub log_level: LogLevel,
    pub log_retention_days: u16,
    /// Vide pour la police à chasse fixe du système.
    pub terminal_font: String,
    pub terminal_font_size: u16,
    /// Lignes gardées au-dessus de l'écran.
    pub terminal_scrollback: u32,
    pub terminal_theme: TerminalTheme,
    pub terminal_renderer: TerminalRenderer,
    /// Ajouter des couleurs aux shells distants qui n'en ont pas, le temps de la session.
    pub terminal_colors: bool,
    /// Reconnecter après une coupure du réseau, jamais après une fermeture voulue.
    pub auto_reconnect: bool,
    /// Telnet envoie tout en clair : il reste coupé tant que l'utilisateur ne l'autorise pas.
    pub telnet_enabled: bool,
    /// Inactivité après laquelle le coffre se verrouille.
    pub vault_lock_minutes: u16,
    /// Durée de vie d'un secret copié dans le presse-papiers.
    pub clipboard_seconds: u16,
    /// Copier et coller avec le bureau RDP qui a le clavier, sans autre geste.
    pub share_clipboard: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: ThemePreference::System,
            sidebar_collapsed: false,
            sidebar_width: 248,
            log_level: LogLevel::Info,
            log_retention_days: 14,
            terminal_font: String::new(),
            terminal_font_size: 13,
            terminal_scrollback: 10_000,
            terminal_theme: TerminalTheme::Vortex,
            terminal_renderer: TerminalRenderer::Auto,
            terminal_colors: true,
            auto_reconnect: true,
            telnet_enabled: false,
            vault_lock_minutes: 10,
            clipboard_seconds: 30,
            share_clipboard: true,
        }
    }
}

/// Seuls les champs présents sont modifiés. Un champ inconnu est refusé.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct SettingsPatch {
    pub theme: Option<ThemePreference>,
    pub sidebar_collapsed: Option<bool>,
    pub sidebar_width: Option<u16>,
    pub log_level: Option<LogLevel>,
    pub log_retention_days: Option<u16>,
    pub terminal_font: Option<String>,
    pub terminal_font_size: Option<u16>,
    pub terminal_scrollback: Option<u32>,
    pub terminal_theme: Option<TerminalTheme>,
    pub terminal_renderer: Option<TerminalRenderer>,
    pub terminal_colors: Option<bool>,
    pub auto_reconnect: Option<bool>,
    pub telnet_enabled: Option<bool>,
    pub vault_lock_minutes: Option<u16>,
    pub clipboard_seconds: Option<u16>,
    pub share_clipboard: Option<bool>,
}

impl Database {
    pub fn settings(&self) -> AppResult<AppSettings> {
        let connection = self.lock()?;
        let mut settings = AppSettings::default();
        let mut statement = connection.prepare("SELECT key, value FROM setting")?;
        let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
        for row in rows {
            let (key, value) = row?;
            match key.as_str() {
                "theme" => read(&value, &mut settings.theme),
                "sidebar_collapsed" => read(&value, &mut settings.sidebar_collapsed),
                "sidebar_width" => read(&value, &mut settings.sidebar_width),
                "log_level" => read(&value, &mut settings.log_level),
                "log_retention_days" => read(&value, &mut settings.log_retention_days),
                "terminal_font" => read(&value, &mut settings.terminal_font),
                "terminal_font_size" => read(&value, &mut settings.terminal_font_size),
                "terminal_scrollback" => read(&value, &mut settings.terminal_scrollback),
                "terminal_theme" => read(&value, &mut settings.terminal_theme),
                "terminal_renderer" => read(&value, &mut settings.terminal_renderer),
                "terminal_colors" => read(&value, &mut settings.terminal_colors),
                "auto_reconnect" => read(&value, &mut settings.auto_reconnect),
                "telnet_enabled" => read(&value, &mut settings.telnet_enabled),
                "vault_lock_minutes" => read(&value, &mut settings.vault_lock_minutes),
                "clipboard_seconds" => read(&value, &mut settings.clipboard_seconds),
                "share_clipboard" => read(&value, &mut settings.share_clipboard),
                _ => {}
            }
        }
        Ok(settings)
    }

    pub fn update_settings(&self, patch: &SettingsPatch) -> AppResult<AppSettings> {
        validate(patch)?;
        {
            let mut connection = self.lock()?;
            let transaction = connection.transaction()?;
            let write = |key: &str, value: Option<serde_json::Value>| -> AppResult<()> {
                if let Some(value) = value {
                    transaction.execute(
                        "INSERT INTO setting (key, value, updated_at) VALUES (?1, ?2, ?3)
                         ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                        params![key, value.to_string(), now()],
                    )?;
                }
                Ok(())
            };
            write("theme", patch.theme.map(|v| serde_json::json!(v)))?;
            write("sidebar_collapsed", patch.sidebar_collapsed.map(Into::into))?;
            write("sidebar_width", patch.sidebar_width.map(Into::into))?;
            write("log_level", patch.log_level.map(|v| serde_json::json!(v)))?;
            write("log_retention_days", patch.log_retention_days.map(Into::into))?;
            write("terminal_font", patch.terminal_font.as_deref().map(|v| v.trim().into()))?;
            write("terminal_font_size", patch.terminal_font_size.map(Into::into))?;
            write("terminal_scrollback", patch.terminal_scrollback.map(Into::into))?;
            write("terminal_theme", patch.terminal_theme.map(|v| serde_json::json!(v)))?;
            write("terminal_renderer", patch.terminal_renderer.map(|v| serde_json::json!(v)))?;
            write("terminal_colors", patch.terminal_colors.map(Into::into))?;
            write("auto_reconnect", patch.auto_reconnect.map(Into::into))?;
            write("telnet_enabled", patch.telnet_enabled.map(Into::into))?;
            write("vault_lock_minutes", patch.vault_lock_minutes.map(Into::into))?;
            write("clipboard_seconds", patch.clipboard_seconds.map(Into::into))?;
            write("share_clipboard", patch.share_clipboard.map(Into::into))?;
            transaction.commit()?;
        }
        self.settings()
    }
}

/// Une valeur illisible laisse la valeur par défaut : une préférence abîmée
/// ne doit pas empêcher le démarrage.
fn read<T: DeserializeOwned>(json: &str, target: &mut T) {
    if let Ok(value) = serde_json::from_str(json) {
        *target = value;
    }
}

fn validate(patch: &SettingsPatch) -> AppResult<()> {
    if patch.sidebar_width.is_some_and(|w| !SIDEBAR_WIDTH.contains(&w)) {
        return Err(AppError::invalid("La largeur de la barre latérale doit être entre 200 et 360 px."));
    }
    if patch.log_retention_days.is_some_and(|d| !LOG_RETENTION_DAYS.contains(&d)) {
        return Err(AppError::invalid("La conservation des journaux doit être entre 1 et 90 jours."));
    }
    if patch.vault_lock_minutes.is_some_and(|m| !VAULT_LOCK_MINUTES.contains(&m)) {
        return Err(AppError::invalid("Le verrouillage du coffre doit être entre 1 et 240 minutes."));
    }
    if patch.clipboard_seconds.is_some_and(|s| !CLIPBOARD_SECONDS.contains(&s)) {
        return Err(AppError::invalid("L'effacement du presse-papiers doit être entre 10 et 300 secondes."));
    }
    // Le nom entre dans une règle de style : seuls lettres, chiffres, espaces et tirets y ont leur place.
    if patch.terminal_font.as_deref().is_some_and(|font| {
        font.chars().count() > 80
            || !font.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
    }) {
        return Err(AppError::invalid("Ce nom de police n'est pas valide."));
    }
    if patch.terminal_font_size.is_some_and(|size| !TERMINAL_FONT_SIZE.contains(&size)) {
        return Err(AppError::invalid("La taille du texte doit être entre 9 et 28 points."));
    }
    if patch.terminal_scrollback.is_some_and(|lines| !TERMINAL_SCROLLBACK.contains(&lines)) {
        return Err(AppError::invalid("L'historique du terminal doit être entre 100 et 100 000 lignes."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;

    #[test]
    fn une_base_neuve_donne_les_valeurs_par_defaut() {
        assert_eq!(Database::in_memory().unwrap().settings().unwrap(), AppSettings::default());
    }

    #[test]
    fn seuls_les_champs_fournis_changent() {
        let db = Database::in_memory().unwrap();
        db.update_settings(&SettingsPatch { theme: Some(ThemePreference::Dark), ..Default::default() })
            .unwrap();
        let settings =
            db.update_settings(&SettingsPatch { sidebar_width: Some(300), ..Default::default() }).unwrap();
        assert_eq!(settings.theme, ThemePreference::Dark);
        assert_eq!(settings.sidebar_width, 300);
        assert_eq!(settings.log_level, LogLevel::Info);
    }

    #[test]
    fn une_valeur_hors_limites_est_refusee_sans_rien_ecrire() {
        let db = Database::in_memory().unwrap();
        let patch = SettingsPatch {
            theme: Some(ThemePreference::Dark),
            sidebar_width: Some(4000),
            ..Default::default()
        };
        assert_eq!(db.update_settings(&patch).unwrap_err().code, ErrorCode::InvalidInput);
        assert_eq!(db.settings().unwrap(), AppSettings::default());
    }

    #[test]
    fn une_preference_abimee_revient_a_sa_valeur_par_defaut() {
        let db = Database::in_memory().unwrap();
        db.lock()
            .unwrap()
            .execute("INSERT INTO setting VALUES ('theme', '\"rose\"', '2026-01-01')", [])
            .unwrap();
        assert_eq!(db.settings().unwrap().theme, ThemePreference::System);
    }

    #[test]
    fn un_champ_inconnu_est_refuse() {
        assert!(serde_json::from_str::<SettingsPatch>(r#"{"motDePasse":"x"}"#).is_err());
    }
}
