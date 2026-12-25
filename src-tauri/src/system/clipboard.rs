//! Copie d'un secret : hors des historiques du système quand il le permet, puis effacée.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use arboard::Clipboard;
#[cfg(target_os = "macos")]
use arboard::SetExtApple;
#[cfg(all(unix, not(target_os = "macos")))]
use arboard::SetExtLinux;
#[cfg(windows)]
use arboard::SetExtWindows;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::secret::Secret;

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
