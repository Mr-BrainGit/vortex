//! Test d'accès : résolution du nom puis ouverture TCP. Aucune donnée n'est envoyée au serveur.

use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use serde::Serialize;
use ts_rs::TS;

/// Première étape en échec, ou succès.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProbeOutcome {
    Reachable,
    NameNotFound,
    Refused,
    TimedOut,
    Unreachable,
}

/// Le délai couvre l'ensemble des adresses. La résolution du nom suit celui du système.
pub fn probe(host: &str, port: u16, timeout: Duration) -> ProbeOutcome {
    let Ok(addresses) = (host, port).to_socket_addrs() else { return ProbeOutcome::NameNotFound };
    let deadline = Instant::now() + timeout;
    let mut outcome = ProbeOutcome::NameNotFound;
    for address in addresses {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return ProbeOutcome::TimedOut;
        }
        outcome = match TcpStream::connect_timeout(&address, left) {
            Ok(_) => return ProbeOutcome::Reachable,
            Err(error) => match error.kind() {
                ErrorKind::ConnectionRefused => ProbeOutcome::Refused,
                ErrorKind::TimedOut | ErrorKind::WouldBlock => ProbeOutcome::TimedOut,
                _ => ProbeOutcome::Unreachable,
            },
        };
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn un_port_ouvert_est_joignable_et_un_port_ferme_est_refuse() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        // Windows insiste deux secondes avant d'annoncer un refus.
        let limit = Duration::from_secs(5);
        assert_eq!(probe("127.0.0.1", port, limit), ProbeOutcome::Reachable);
        // Un port libéré pourrait être repris aussitôt par un autre test. Le port 1 n'est à personne.
        assert_eq!(probe("127.0.0.1", 1, limit), ProbeOutcome::Refused);
    }

    #[test]
    fn un_nom_inconnu_est_signale() {
        assert_eq!(probe("absent.invalid", 22, Duration::from_secs(2)), ProbeOutcome::NameNotFound);
    }
}
