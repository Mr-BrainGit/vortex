//! La fenêtre n'affiche que l'interface livrée avec Vortex. La CSP ne limite pas la navigation : sans
//! cette règle, un lien ouvrirait une page distante à la place de l'application.

use tauri::Url;
use tauri::plugin::{Builder, TauriPlugin};

pub fn plugin() -> TauriPlugin<tauri::Wry> {
    Builder::new("navigation").on_navigation(|_, url| allowed(url, cfg!(debug_assertions))).build()
}

fn allowed(url: &Url, development: bool) -> bool {
    match (url.scheme(), url.host_str()) {
        ("tauri", Some("localhost")) => true,
        // Adresse de l'interface sous Windows.
        ("http" | "https", Some("tauri.localhost")) => url.port().is_none(),
        ("http", Some("localhost")) => development && url.port() == Some(14200),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seule_l_interface_de_vortex_s_affiche() {
        let ok = |url: &str| allowed(&url.parse().unwrap(), false);
        assert!(ok("tauri://localhost/outils/dns"));
        assert!(ok("http://tauri.localhost/"));
        for refused in [
            "https://exemple.fr/",
            "http://localhost:14200/",
            "http://tauri.localhost:8080/",
            "http://tauri.localhost.exemple.fr/",
            "file:///etc/passwd",
            "data:text/html,a",
            "javascript:alert(1)",
        ] {
            assert!(!ok(refused), "{refused}");
        }
        assert!(allowed(&"http://localhost:14200/".parse().unwrap(), true));
    }
}
