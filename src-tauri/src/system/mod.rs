//! Ce qui dépend du système d'exploitation : accent, menus, journaux.

pub mod accent;
pub mod clipboard;
pub mod keyboard;
pub mod logging;
#[cfg(target_os = "macos")]
pub mod menu;
pub mod navigation;
pub mod platform;
pub mod quit;
pub mod reveal;
