//! Scan de ports, volontairement limité : une seule machine, 1 024 ports, une connexion TCP complète
//! et ordinaire par port, et l'accord explicite de l'utilisateur. Rien n'est fait pour passer inaperçu.

use std::time::Duration;

use futures_util::{StreamExt, stream};
use serde::Serialize;
use tokio::sync::Mutex;
use ts_rs::TS;

use super::probe::ProbeOutcome;
use super::resolve;
use super::tcp::connect;
use crate::error::{AppError, AppResult};

pub const MAX_PORTS: usize = 1024;
const TOGETHER: usize = 48;
/// Windows insiste deux secondes avant d'annoncer un refus : plus court, un port fermé paraîtrait muet.
const WAIT: Duration = Duration::from_millis(if cfg!(windows) { 3000 } else { 1500 });

/// Un seul scan à la fois, dans toute l'application.
static BUSY: Mutex<()> = Mutex::const_new(());

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct ScanReport {
    pub address: String,
    pub open: Vec<u16>,
    pub closed: u32,
    /// Sans réponse : sans doute un pare-feu.
    pub silent: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct ScanProgress {
    pub port: u16,
    pub open: bool,
    pub done: u32,
    pub total: u32,
}

/// « 22, 80, 8000-8100 », sans doublon et dans l'ordre.
pub fn parse(text: &str) -> AppResult<Vec<u16>> {
    let wrong = |part: &str| {
        AppError::invalid(format!("« {part} » n'est ni un port ni un intervalle."))
            .action("Exemple : 22, 80, 443, 8000-8100.")
    };
    let mut ports = Vec::new();
    for part in text.split([',', ' ', ';']).map(str::trim).filter(|part| !part.is_empty()) {
        let port = |text: &str| text.trim().parse::<u16>().ok().filter(|port| *port > 0);
        let (first, last) = match part.split_once('-') {
            Some((first, last)) => (port(first), port(last)),
            None => (port(part), port(part)),
        };
        match (first, last) {
            (Some(first), Some(last)) if first <= last => ports.extend(first..=last),
            _ => return Err(wrong(part)),
        }
        // Des intervalles répétés ne doivent pas remplir la mémoire.
        ports.sort_unstable();
        ports.dedup();
    }
    match ports.len() {
        0 => Err(AppError::invalid("Indiquez au moins un port.")),
        count if count > MAX_PORTS => Err(AppError::invalid(format!(
            "Un scan couvre {MAX_PORTS} ports au plus, et vous en demandez {count}."
        ))),
        _ => Ok(ports),
    }
}

pub async fn scan(
    host: &str,
    ports: &[u16],
    authorized: bool,
    progress: impl Fn(ScanProgress),
) -> AppResult<ScanReport> {
    if !authorized {
        return Err(AppError::invalid("Confirmez d'abord que vous avez le droit de tester cette machine."));
    }
    if ports.len() > MAX_PORTS {
        return Err(AppError::invalid("Ce scan couvre trop de ports."));
    }
    let _one = BUSY.try_lock().map_err(|_| AppError::invalid("Un scan est déjà en cours."))?;
    let address = resolve(host, 0).await?[0];
    tracing::info!(ports = ports.len(), "scan de ports demandé par l'utilisateur");
    let mut report = ScanReport { address: address.ip().to_string(), open: Vec::new(), closed: 0, silent: 0 };
    let mut results = stream::iter(ports.iter().copied())
        .map(|port| async move {
            let mut address = address;
            address.set_port(port);
            (port, connect(address, WAIT).await.map(drop))
        })
        .buffer_unordered(TOGETHER);
    let mut done = 0;
    while let Some((port, result)) = results.next().await {
        done += 1;
        match result {
            Ok(()) => report.open.push(port),
            Err(ProbeOutcome::Refused) => report.closed += 1,
            Err(_) => report.silent += 1,
        }
        progress(ScanProgress { port, open: result.is_ok(), done, total: ports.len() as u32 });
    }
    report.open.sort_unstable();
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn les_ports_se_lisent_seuls_ou_par_intervalle() {
        assert_eq!(parse("443, 22 80-82;81").unwrap(), [22, 80, 81, 82, 443]);
        for text in ["", "0", "70000", "90-80", "http", "1-2-3", "-5"] {
            assert!(parse(text).is_err(), "{text:?}");
        }
        assert_eq!(parse("1-1024").unwrap().len(), MAX_PORTS);
        assert!(parse("1-65535").is_err());
    }

    #[tokio::test]
    async fn un_scan_demande_un_accord_et_trouve_les_ports_ouverts() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let open = listener.local_addr().unwrap().port();
        let refused = scan("127.0.0.1", &[open], false, |_| panic!("rien ne doit partir")).await;
        assert!(refused.is_err());

        let seen = Cell::new(0);
        let report = scan("127.0.0.1", &[1, open], true, |step| seen.set(step.done)).await.unwrap();
        assert_eq!((report.open, report.closed, report.silent), (vec![open], 1, 0));
        assert_eq!(seen.get(), 2);

        // Un second scan attend la fin du premier.
        let _busy = BUSY.lock().await;
        assert!(scan("127.0.0.1", &[1], true, |_| {}).await.is_err());
    }
}
