//! Supervision d'un serveur connecté. Rien n'est mesuré sans que l'utilisateur l'ait demandé, et les
//! commandes, que l'interface affiche, ne font que lire. Aucune valeur saisie n'y entre.
//!
//! Une mesure absente reste absente : elle n'est jamais estimée ni remplacée par zéro.

mod commands;
mod parse;

use std::time::Instant;

use serde::Serialize;
use ts_rs::TS;

pub use commands::{PROBE, System};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Usage {
    /// En octets.
    #[ts(type = "number")]
    pub used: u64,
    #[ts(type = "number")]
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Disk {
    pub mount: String,
    pub usage: Usage,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Interface {
    pub name: String,
    pub up: Option<bool>,
    pub addresses: Vec<String>,
    /// Octets par seconde depuis la mesure précédente.
    pub received: Option<f64>,
    pub sent: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Metrics {
    /// Système annoncé par le serveur, comme « Linux 6.12.4 ».
    pub system: String,
    /// Le processeur et les débits se calculent entre deux mesures : celle-ci est la première.
    pub first: bool,
    /// En pour cent, tous cœurs confondus.
    pub cpu: Option<f64>,
    pub cores: Option<u32>,
    pub memory: Option<Usage>,
    pub swap: Option<Usage>,
    /// Sur 1, 5 et 15 minutes.
    pub load: Option<[f64; 3]>,
    /// En secondes.
    #[ts(type = "number | null")]
    pub uptime: Option<u64>,
    pub disks: Option<Vec<Disk>>,
    pub interfaces: Option<Vec<Interface>>,
}

/// Commandes lancées sur un système, montrées avant que l'utilisateur n'accepte la supervision.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct MonitorCommands {
    pub system: &'static str,
    pub commands: Vec<&'static str>,
}

pub fn all_commands() -> Vec<MonitorCommands> {
    let listed = [("Linux", System::Linux), ("macOS", System::Mac), ("Autres Unix", System::Posix)];
    listed.map(|(name, system)| MonitorCommands { system: name, commands: system.commands().to_vec() }).into()
}

/// Compteurs lus sur le serveur, avant tout calcul entre deux mesures.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reading {
    pub system: String,
    pub cpu: Option<Cpu>,
    pub cores: Option<u32>,
    pub memory: Option<Usage>,
    pub swap: Option<Usage>,
    pub load: Option<[f64; 3]>,
    pub uptime: Option<u64>,
    pub disks: Option<Vec<Disk>>,
    pub interfaces: Option<Vec<Counters>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cpu {
    /// Temps écoulé depuis le démarrage, occupé et total.
    Ticks { busy: u64, total: u64 },
    /// Le système l'a calculé lui-même.
    Percent(f64),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Counters {
    pub name: String,
    pub up: Option<bool>,
    pub addresses: Vec<String>,
    pub received: u64,
    pub sent: u64,
}

/// Mesure précédente d'un serveur, gardée pour les calculs.
pub struct Sample {
    pub at: Instant,
    pub reading: Reading,
}

/// Compteur remis à zéro entre deux mesures, par exemple après un redémarrage : pas de débit.
fn rate(before: u64, after: u64, seconds: f64) -> Option<f64> {
    let grown = after.checked_sub(before)?;
    (seconds > 0.0).then_some(grown as f64 / seconds)
}

pub fn metrics(before: Option<&Sample>, now: &Sample) -> Metrics {
    let reading = now.reading.clone();
    let cpu = match (before.and_then(|before| before.reading.cpu), reading.cpu) {
        (_, Some(Cpu::Percent(percent))) => Some(percent),
        (Some(Cpu::Ticks { busy, total }), Some(Cpu::Ticks { busy: busy_now, total: total_now })) => {
            match (busy_now.checked_sub(busy), total_now.checked_sub(total)) {
                (Some(busy), Some(total)) if total > 0 => {
                    Some((busy as f64 / total as f64 * 100.0).min(100.0))
                }
                _ => None,
            }
        }
        _ => None,
    };
    let seconds = before.map_or(0.0, |before| now.at.duration_since(before.at).as_secs_f64());
    let previous = before.and_then(|before| before.reading.interfaces.as_ref());
    let interfaces = reading.interfaces.map(|interfaces| {
        let measured = interfaces.into_iter().map(|now| {
            let old = previous.and_then(|all| all.iter().find(|old| old.name == now.name));
            Interface {
                received: old.and_then(|old| rate(old.received, now.received, seconds)),
                sent: old.and_then(|old| rate(old.sent, now.sent, seconds)),
                name: now.name,
                up: now.up,
                addresses: now.addresses,
            }
        });
        measured.collect()
    });
    Metrics {
        system: reading.system,
        first: before.is_none(),
        cpu,
        cores: reading.cores,
        memory: reading.memory,
        swap: reading.swap,
        load: reading.load,
        uptime: reading.uptime,
        disks: reading.disks,
        interfaces,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn sample(at: Instant, busy: u64, received: u64) -> Sample {
        let eth0 = Counters { name: "eth0".into(), received, ..Counters::default() };
        let reading = Reading {
            cpu: Some(Cpu::Ticks { busy, total: busy + 300 }),
            interfaces: Some(vec![eth0]),
            ..Reading::default()
        };
        Sample { at, reading }
    }

    #[test]
    fn le_processeur_et_les_debits_demandent_deux_mesures() {
        let start = Instant::now();
        let first = sample(start, 100, 1000);
        let alone = metrics(None, &first);
        assert!(alone.first && alone.cpu.is_none());
        assert_eq!(alone.interfaces.unwrap()[0].received, None);

        let mut second = sample(start + Duration::from_secs(5), 150, 6000);
        second.reading.cpu = Some(Cpu::Ticks { busy: 150, total: 600 });
        let after = metrics(Some(&first), &second);
        assert_eq!(after.cpu, Some(25.0));
        assert_eq!(after.interfaces.unwrap()[0].received, Some(1000.0));
    }

    #[test]
    fn un_redemarrage_ne_donne_pas_de_valeur_absurde() {
        let start = Instant::now();
        let after = sample(start + Duration::from_secs(5), 10, 5);
        let metrics = metrics(Some(&sample(start, 900, 9000)), &after);
        assert_eq!((metrics.cpu, metrics.interfaces.unwrap()[0].received), (None, None));
    }
}
