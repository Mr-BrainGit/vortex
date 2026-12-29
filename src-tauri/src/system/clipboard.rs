//! Copie d'un secret : hors des historiques du système quand il le permet, puis effacée.
//! Lecture du texte copié, pour un bureau distant.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use arboard::Clipboard;
#[cfg(target_os = "macos")]
use arboard::SetExtApple;
#[cfg(all(unix, not(target_os = "macos")))]
use arboard::SetExtLinux;
#[cfg(windows)]
use arboard::SetExtWindows;
use zeroize::Zeroizing;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::secret::Secret;

/// Au-delà, le texte n'est pas proposé.
const MAX_TEXT: usize = 4 * 1024 * 1024;

pub enum Found {
    Text(Zeroizing<String>),
    /// Un mot de passe, d'après Vortex ou le programme qui l'a copié.
    Withheld,
    Nothing,
}

#[derive(Default)]
struct Current {
    /// Gardé ouvert : sous Linux, le contenu disparaît avec celui qui l'a copié.
    clipboard: Option<Clipboard>,
    copied: Option<Secret>,
    /// Une copie plus récente a son propre délai.
    turn: u64,
}

#[derive(Default, Clone)]
pub struct SecretClipboard(Arc<Mutex<Current>>);

impl SecretClipboard {
    fn current(&self) -> MutexGuard<'_, Current> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn copy(&self, text: Secret, seconds: u16) -> AppResult<()> {
        let failed = |_| {
            AppError::new(ErrorCode::Internal, "Le presse-papiers est inaccessible.").action("Réessayez.")
        };
        let mut current = self.current();
        if current.clipboard.is_none() {
            current.clipboard = Some(Clipboard::new().map_err(failed)?);
        }
        if let Some(clipboard) = &mut current.clipboard {
            let set = clipboard.set().exclude_from_history();
            #[cfg(windows)]
            let set = set.exclude_from_cloud();
            set.text(text.expose()).map_err(failed)?;
        }
        current.copied = Some(text);
        current.turn += 1;
        let (turn, this) = (current.turn, self.clone());
        drop(current);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(seconds.into())).await;
            if this.current().turn == turn {
                this.clear();
            }
        });
        Ok(())
    }

    /// Texte copié dans n'importe quelle application.
    pub fn read(&self) -> Found {
        if concealed() {
            return Found::Withheld;
        }
        let text = match Clipboard::new().and_then(|mut clipboard| clipboard.get_text()) {
            Ok(text) => text,
            Err(error) => {
                tracing::debug!(%error, "aucun texte lu dans le presse-papiers");
                return Found::Nothing;
            }
        };
        let text = Secret::new(text);
        if self.current().copied.as_ref() == Some(&text) {
            return Found::Withheld;
        }
        match text.expose() {
            text if text.is_empty() || text.len() > MAX_TEXT => Found::Nothing,
            text => Found::Text(Zeroizing::new(text.to_owned())),
        }
    }

    /// Ne touche pas à ce que l'utilisateur a copié depuis.
    pub fn clear(&self) {
        let mut current = self.current();
        let Some(secret) = current.copied.take() else { return };
        let Some(clipboard) = &mut current.clipboard else { return };
        if clipboard.get_text().is_ok_and(|text| Secret::new(text) == secret) {
            let _ = clipboard.clear();
        }
    }
}

/// Marque que les gestionnaires de mots de passe posent sur ce qu'ils copient.
#[cfg(target_os = "macos")]
fn concealed() -> bool {
    let types = objc2_app_kit::NSPasteboard::generalPasteboard().types();
    types.is_some_and(|types| types.iter().any(|kind| kind.to_string() == "org.nspasteboard.ConcealedType"))
}

#[cfg(windows)]
fn concealed() -> bool {
    clipboard_win::register_format("ExcludeClipboardContentFromMonitorProcessing")
        .is_some_and(|format| clipboard_win::is_format_avail(format.get()))
}

/// Aucune marque n'y est commune à tous les bureaux.
#[cfg(not(any(windows, target_os = "macos")))]
fn concealed() -> bool {
    false
}
