//! Test TCP : chaque adresse de l'hôte, le temps de connexion, et ce que le service répond.

use std::io::ErrorKind;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;
use ts_rs::TS;

use super::probe::ProbeOutcome;
use super::{readable, resolve};
use crate::error::AppResult;

const CONNECT: Duration = Duration::from_secs(5);
/// Un service bavard, comme SSH ou SMTP, se présente dès la connexion.
const GREETING: Duration = Duration::from_millis(1500);
const REPLY: Duration = Duration::from_secs(5);
/// Silence qui marque la fin d'une réponse.
const QUIET: Duration = Duration::from_millis(400);
const MAX_REPLY: usize = 16 * 1024;

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct TcpAttempt {
    pub address: String,
    pub outcome: ProbeOutcome,
    pub milliseconds: f64,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct TcpReport {
    pub attempts: Vec<TcpAttempt>,
    /// Ce que le service a envoyé. `null` si aucune adresse n'est joignable.
    pub reply: Option<String>,
}

pub fn milliseconds(since: Instant) -> f64 {
    (since.elapsed().as_secs_f64() * 10_000.0).round() / 10.0
}

pub async fn connect(address: SocketAddr, limit: Duration) -> Result<TcpStream, ProbeOutcome> {
    match timeout(limit, TcpStream::connect(address)).await {
        Ok(Ok(stream)) => Ok(stream),
        Err(_) => Err(ProbeOutcome::TimedOut),
        Ok(Err(error)) => Err(match error.kind() {
            ErrorKind::ConnectionRefused => ProbeOutcome::Refused,
            ErrorKind::TimedOut => ProbeOutcome::TimedOut,
            _ => ProbeOutcome::Unreachable,
        }),
    }
}

/// Première adresse de l'hôte qui accepte la connexion, ou la dernière raison de l'échec.
pub async fn reach(
    host: &str,
    port: u16,
    limit: Duration,
) -> AppResult<Result<(TcpStream, SocketAddr), ProbeOutcome>> {
    let mut last = ProbeOutcome::Unreachable;
    for address in resolve(host, port).await? {
        match connect(address, limit).await {
            Ok(stream) => return Ok(Ok((stream, address))),
            Err(outcome) => last = outcome,
        }
    }
    Ok(Err(last))
}

async fn read(stream: &mut TcpStream, first: Duration, reply: &mut Vec<u8>) {
    let mut wait = first;
    let mut buffer = [0; 4096];
    while reply.len() < MAX_REPLY {
        match timeout(wait, stream.read(&mut buffer)).await {
            Ok(Ok(count)) if count > 0 => reply.extend_from_slice(&buffer[..count]),
            _ => break,
        }
        wait = QUIET;
    }
    reply.truncate(MAX_REPLY);
}

/// Sans `text`, rien n'est envoyé au service.
pub async fn test(host: &str, port: u16, text: Option<&str>) -> AppResult<TcpReport> {
    let mut report = TcpReport { attempts: Vec::new(), reply: None };
    for address in resolve(host, port).await? {
        let start = Instant::now();
        let result = connect(address, CONNECT).await;
        let milliseconds = milliseconds(start);
        let outcome = match &result {
            Ok(_) => ProbeOutcome::Reachable,
            Err(outcome) => *outcome,
        };
        report.attempts.push(TcpAttempt { address: address.ip().to_string(), outcome, milliseconds });
        if let (Ok(mut stream), None) = (result, &report.reply) {
            let mut reply = Vec::new();
            match text {
                None => read(&mut stream, GREETING, &mut reply).await,
                Some(text) => {
                    let lines = text.replace("\r\n", "\n").replace('\n', "\r\n");
                    if stream.write_all(lines.as_bytes()).await.is_ok() {
                        read(&mut stream, REPLY, &mut reply).await;
                    }
                }
            }
            report.reply = Some(readable(&reply));
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn la_reponse_du_service_est_lue() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                stream.write_all(b"bonjour\r\n").await.unwrap();
                let mut line = [0; 6];
                if stream.read_exact(&mut line).await.is_ok() {
                    stream.write_all(&line).await.unwrap();
                }
            }
        });
        let report = test("127.0.0.1", port, None).await.unwrap();
        assert_eq!(report.attempts[0].outcome, ProbeOutcome::Reachable);
        assert_eq!(report.reply.as_deref(), Some("bonjour\n"));
        let report = test("127.0.0.1", port, Some("PING\n")).await.unwrap();
        assert_eq!(report.reply.as_deref(), Some("bonjour\nPING\n"));
    }

    #[tokio::test]
    async fn un_port_ferme_est_refuse_sans_reponse() {
        let report = test("127.0.0.1", 1, None).await.unwrap();
        assert_eq!(report.attempts[0].outcome, ProbeOutcome::Refused);
        assert!(report.reply.is_none());
        assert!(test("absent.invalid", 80, None).await.is_err());
    }
}
