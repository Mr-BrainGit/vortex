//! Vortex, cœur de l'application. Seuls `commands` et `system` connaissent Tauri.

mod commands;
mod error;
mod files;
#[cfg(test)]
mod hostile;
mod import;
mod login;
mod monitor;
mod network;
mod plain;
mod rdp;
mod secret;
mod sessions;
mod ssh;
mod state;
mod storage;
mod system;
mod vault;
mod vnc;

use tauri::{Emitter, Manager, RunEvent, WindowEvent};
use tauri_plugin_window_state::StateFlags;

use state::AppState;

/// Émis quand la fenêtre reprend le focus : la couleur d'accent a pu changer.
const ACCENT_EVENT: &str = "accent-changed";

pub fn run() -> tauri::Result<()> {
    // La fenêtre reste masquée jusqu'au premier affichage de l'interface.
    let window_state = tauri_plugin_window_state::Builder::default()
        .with_state_flags(StateFlags::all() & !StateFlags::VISIBLE & !StateFlags::DECORATIONS)
        .build();

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(window_state)
        .plugin(system::navigation::plugin())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            let state = AppState::start(app.handle())?;
            app.manage(state);
            Ok(())
        })
        .on_window_event(|window, event| {
            match event {
                WindowEvent::Focused(true) => {
                    let _ = window.emit(ACCENT_EVENT, system::accent::current());
                }
                // Fermer la fenêtre quitte Vortex : même question que « Quitter ».
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    system::quit::request(window.app_handle());
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::app::app_bootstrap,
            commands::settings::settings_update,
            commands::dashboard::dashboard_get,
            commands::library::library_get,
            commands::library::connection_save,
            commands::library::connection_duplicate,
            commands::library::connections_move,
            commands::library::connections_favorite,
            commands::library::connections_color,
            commands::library::connections_delete,
            commands::library::folder_save,
            commands::library::folder_move,
            commands::library::folder_delete,
            commands::exchange::import_ssh_config,
            commands::exchange::import_file,
            commands::exchange::import_apply,
            commands::exchange::connections_export,
            commands::exchange::key_file_pick,
            commands::network::connection_probe,
            commands::network::tool_stop,
            commands::network::tcp_test,
            commands::network::route_probe,
            commands::network::dns_lookup,
            commands::network::whois_lookup,
            commands::network::port_scan,
            commands::network::tls_inspect,
            commands::network::http_send,
            commands::sessions::session_open,
            commands::sessions::session_test,
            commands::sessions::session_answer,
            commands::sessions::session_write,
            commands::sessions::sessions_broadcast,
            commands::sessions::session_resize,
            commands::sessions::session_break,
            commands::sessions::screen_open,
            commands::sessions::screen_send,
            commands::sessions::screen_clipboard,
            commands::sessions::serial_ports,
            commands::sessions::session_acknowledge,
            commands::sessions::session_close,
            commands::sessions::monitor_commands,
            commands::sessions::session_measure,
            commands::sessions::host_key_replace,
            commands::sessions::session_history_get,
            commands::sessions::session_history_clear,
            commands::workspaces::workspaces_get,
            commands::workspaces::workspace_save,
            commands::workspaces::workspace_delete,
            commands::terminal::terminal_export,
            commands::documents::document_open,
            commands::documents::document_save,
            commands::vault::vault_status,
            commands::vault::vault_create,
            commands::vault::vault_unlock,
            commands::vault::vault_recover,
            commands::vault::vault_lock,
            commands::vault::vault_touch,
            commands::vault::vault_change_password,
            commands::vault::vault_recovery_create,
            commands::vault::secrets_get,
            commands::vault::secret_save,
            commands::vault::secret_delete,
            commands::vault::secret_reveal,
            commands::vault::secret_copy,
            commands::vault::secret_copy_text,
            commands::vault::password_generate,
            commands::vault::vault_export,
            commands::vault::vault_import,
            commands::vault::session_send_secret,
            commands::keys::ssh_keys_get,
            commands::keys::ssh_key_generate,
            commands::keys::ssh_key_import,
            commands::keys::ssh_key_export,
            commands::keys::ssh_key_install,
            commands::files::files_open,
            commands::files::remote_list,
            commands::files::remote_create,
            commands::files::remote_rename,
            commands::files::remote_delete,
            commands::files::remote_set_mode,
            commands::files::remote_read_text,
            commands::files::remote_write_text,
            commands::files::local_places,
            commands::files::local_list,
            commands::files::local_create_folder,
            commands::files::local_pick_files,
            commands::files::local_pick_folder,
            commands::files::local_reveal,
            commands::files::transfer_start,
            commands::files::transfer_retry,
            commands::files::transfer_cancel,
            commands::files::transfers_forget,
        ]);

    #[cfg(target_os = "macos")]
    let builder = builder.menu(system::menu::build).on_menu_event(system::menu::forward);

    builder.build(tauri::generate_context!())?.run(|app, event| {
        // Un secret copié juste avant de quitter ne reste pas dans le presse-papiers.
        if let RunEvent::Exit = event {
            app.state::<AppState>().clipboard.clear();
        }
    });
    Ok(())
}
