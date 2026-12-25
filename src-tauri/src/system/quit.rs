//! Quitter, après avoir prévenu si des sessions sont ouvertes.

use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::state::AppState;

pub fn request<R: Runtime>(app: &AppHandle<R>) {
    let state = app.state::<AppState>();
    let (open, transfers) = (state.sessions.open_count(), state.transfers.active_count());
    if open == 0 && transfers == 0 {
        app.exit(0);
        return;
    }
    let message = match (transfers, open) {
        (1, _) => "Un transfert est en cours. Il sera interrompu, et les sessions fermées.".to_owned(),
        (2.., _) => {
            format!("{transfers} transferts sont en cours. Ils seront interrompus, et les sessions fermées.")
        }
        (0, 1) => "Une session est ouverte. Elle sera fermée.".to_owned(),
        _ => format!("{open} sessions sont ouvertes. Elles seront fermées."),
    };
    let mut dialog = app
        .dialog()
        .message(message)
        .title("Quitter Vortex ?")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom("Quitter".into(), "Annuler".into()));
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.parent(&window);
    }
    let app = app.clone();
    dialog.show(move |confirmed| {
        if confirmed {
            app.exit(0);
        }
    });
}
