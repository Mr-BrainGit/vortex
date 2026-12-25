//! Connexion SSH. Seul ce module connaît `russh` : le remplacer ne toucherait pas au reste.

mod agent;
mod auth;
mod colors;
pub mod dialogue;
mod host_keys;
mod keys;
mod link;
mod prompts;
mod shell;

pub use keys::{
    KeyInfo, KeyKind, LocalKey, describe, generate, local_keys, protect, public_key, read_key_file,
};
pub use link::{Context, Link, connect};
#[cfg(all(test, unix))]
pub use prompts::PasswordPrompt;
pub use prompts::Prompts;
pub use shell::{Backlog, End, Input, Options as TerminalOptions, Size, run as run_terminal};
