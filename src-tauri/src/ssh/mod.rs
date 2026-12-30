//! Connexion SSH. Seul ce module connaît `russh` : le remplacer ne toucherait pas au reste.

mod agent;
mod auth;
mod colors;
pub mod dialogue;
mod host_keys;
mod keys;
mod link;
mod pace;
mod prompts;
mod shell;

pub use keys::{
    KeyInfo, KeyKind, LocalKey, describe, generate, local_keys, protect, public_key, read_key_file,
};
pub use link::{Context, Link, Stream, connect, dial, reach};
pub use pace::Pace;
#[cfg(all(test, unix))]
pub use prompts::PasswordPrompt;
pub use prompts::Prompts;
pub use shell::{
    Backlog, Display, End, Input, Options as TerminalOptions, Share, Size, charset, encode,
    run as run_terminal,
};
