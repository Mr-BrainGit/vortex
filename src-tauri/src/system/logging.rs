//! Journal local, configurable. Règle : ni secret, ni hôte, ni nom d'utilisateur.
//! Seuls les messages de Vortex y entrent : la bibliothèque SSH, elle, cite des hôtes et des clés.

use std::path::{Path, PathBuf};

use tracing::level_filters::LevelFilter;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::{Registry, filter::Targets, layer::SubscriberExt, reload, util::SubscriberInitExt};

use crate::storage::{AppSettings, LogLevel};

pub struct Logging {
    directory: PathBuf,
    level: Option<reload::Handle<Targets, Registry>>,
    _guard: Option<WorkerGuard>,
}

impl Logging {
    /// Un journal impossible à ouvrir n'empêche pas l'application de démarrer.
    pub fn start(directory: &Path, settings: &AppSettings) -> Self {
        let appender = RollingFileAppender::builder()
            .rotation(Rotation::DAILY)
            .filename_prefix("vortex")
            .filename_suffix("log")
            .max_log_files(usize::from(settings.log_retention_days))
            .build(directory);
        let Ok(appender) = appender else {
            return Self { directory: directory.to_owned(), level: None, _guard: None };
        };
        let (writer, guard) = tracing_appender::non_blocking(appender);
        let (filter, handle) = reload::Layer::new(filter(settings.log_level));
        let started = tracing_subscriber::registry()
            .with(filter)
            .with(tracing_subscriber::fmt::layer().with_writer(writer).with_ansi(false))
            .try_init()
            .is_ok();
        Self { directory: directory.to_owned(), level: started.then_some(handle), _guard: Some(guard) }
    }

    pub fn set_level(&self, level: LogLevel) {
        if let Some(handle) = &self.level {
            let _ = handle.reload(filter(level));
        }
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }
}

fn filter(level: LogLevel) -> Targets {
    let level = match level {
        LogLevel::Off => LevelFilter::OFF,
        LogLevel::Error => LevelFilter::ERROR,
        LogLevel::Info => LevelFilter::INFO,
        LogLevel::Debug => LevelFilter::DEBUG,
    };
    Targets::new().with_target("vortex_lib", level)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_messages_des_bibliotheques_sont_ecartes() {
        let filter = filter(LogLevel::Debug);
        assert!(filter.would_enable("vortex_lib::ssh", &tracing::Level::DEBUG));
        assert!(!filter.would_enable("russh::client", &tracing::Level::ERROR));
    }
}
