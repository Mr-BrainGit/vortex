// Évite l'ouverture d'une console à côté de la fenêtre sous Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Err(error) = vortex_lib::run() {
        eprintln!("Vortex n'a pas pu démarrer : {error}");
        std::process::exit(1);
    }
}
