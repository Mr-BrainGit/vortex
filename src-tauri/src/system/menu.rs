//! Barre de menus de macOS. Les autres systèmes utilisent la barre de commandes de la fenêtre.

use tauri::menu::{Menu, MenuBuilder, MenuEvent, MenuItem, PredefinedMenuItem as Item, SubmenuBuilder};
use tauri::{AppHandle, Emitter, Runtime};

/// L'interface écoute cet événement ; la charge utile est l'identifiant de l'action.
const EVENT: &str = "menu-action";
/// Seules les actions de Vortex sont transmises, pas les éléments du système.
const PREFIX: &str = "action:";
/// Traité ici : l'élément du système quitterait sans prévenir des sessions ouvertes.
const QUIT: &str = "quit";

pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let action = |id: &str, label: &str, keys: Option<&str>| {
        MenuItem::with_id(app, format!("{PREFIX}{id}"), label, true, keys)
    };

    let vortex = SubmenuBuilder::new(app, "Vortex")
        .item(&Item::about(app, Some("À propos de Vortex"), None)?)
        .separator()
        .item(&action("settings", "Réglages…", Some("Cmd+,"))?)
        .separator()
        .item(&Item::services(app, Some("Services"))?)
        .separator()
        .item(&Item::hide(app, Some("Masquer Vortex"))?)
        .item(&Item::hide_others(app, Some("Masquer les autres"))?)
        .item(&Item::show_all(app, Some("Tout afficher"))?)
        .separator()
        .item(&action(QUIT, "Quitter Vortex", Some("Cmd+Q"))?)
        .build()?;

    let file = SubmenuBuilder::new(app, "Fichier")
        .item(&action("new-connection", "Nouvelle connexion…", Some("Cmd+N"))?)
        .item(&action("new-folder", "Nouveau dossier…", Some("Shift+Cmd+N"))?)
        .separator()
        .item(&action("import", "Importer…", Some("Shift+Cmd+I"))?)
        .item(&action("export", "Exporter…", Some("Shift+Cmd+E"))?)
        .build()?;

    let edit = SubmenuBuilder::new(app, "Édition")
        .item(&Item::undo(app, Some("Annuler"))?)
        .item(&Item::redo(app, Some("Rétablir"))?)
        .separator()
        .item(&Item::cut(app, Some("Couper"))?)
        .item(&Item::copy(app, Some("Copier"))?)
        .item(&Item::paste(app, Some("Coller"))?)
        .item(&Item::select_all(app, Some("Tout sélectionner"))?)
        .separator()
        .item(&action("search", "Rechercher…", Some("Cmd+K"))?)
        .build()?;

    let view = SubmenuBuilder::new(app, "Présentation")
        .item(&action("toggle-sidebar", "Afficher ou masquer la barre latérale", Some("Ctrl+Cmd+S"))?)
        .separator()
        .item(&action("dashboard", "Tableau de bord", Some("Cmd+1"))?)
        .item(&action("connections", "Toutes les connexions", Some("Cmd+2"))?)
        .item(&action("files", "Fichiers", Some("Cmd+3"))?)
        .item(&action("secrets", "Secrets", Some("Cmd+4"))?)
        .item(&action("toolbox", "Boîte à outils", Some("Cmd+5"))?)
        .separator()
        .item(&action("fullscreen", "Plein écran", Some("Ctrl+Cmd+F"))?)
        .build()?;

    let session = SubmenuBuilder::new(app, "Session")
        .item(&action("session-files", "Fichiers du serveur", Some("Shift+Cmd+F"))?)
        .separator()
        .item(&action("split-right", "Diviser à droite", Some("Shift+Cmd+D"))?)
        .item(&action("split-down", "Diviser en bas", Some("Shift+Cmd+S"))?)
        .separator()
        .item(&action("find", "Rechercher dans le terminal", Some("Cmd+F"))?)
        .item(&action("clear", "Effacer l'écran", Some("Shift+Cmd+K"))?)
        .item(&action("export-output", "Exporter la sortie…", None)?)
        .separator()
        .item(&action("reconnect", "Reconnecter", Some("Cmd+R"))?)
        .item(&action("broadcast", "Envoi groupé…", Some("Shift+Cmd+G"))?)
        .item(&action("send-password", "Envoyer le mot de passe du coffre", Some("Shift+Cmd+P"))?)
        .item(&action("workspaces", "Espaces de travail…", None)?)
        .separator()
        .item(&action("close-pane", "Fermer la session", Some("Cmd+W"))?)
        .build()?;

    let window = SubmenuBuilder::new(app, "Fenêtre")
        .item(&Item::minimize(app, Some("Placer dans le Dock"))?)
        .item(&Item::maximize(app, Some("Réduire/Agrandir"))?)
        .separator()
        .item(&action("close-window", "Fermer la fenêtre", Some("Shift+Cmd+W"))?)
        .build()?;

    MenuBuilder::new(app).items(&[&vortex, &file, &edit, &view, &session, &window]).build()
}

pub fn forward<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
    if let Some(action) = event.id().as_ref().strip_prefix(PREFIX) {
        if action == QUIT {
            super::quit::request(app);
        } else {
            let _ = app.emit(EVENT, action);
        }
    }
}
