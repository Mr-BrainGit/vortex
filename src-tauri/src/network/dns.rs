//! Requêtes DNS, au serveur du système ou à un autre. Rien n'est mis en cache.

use std::net::IpAddr;
use std::time::{Duration, Instant};

use hickory_resolver::TokioResolver;
use hickory_resolver::config::{NameServerConfig, ResolverConfig, ResolverOpts};
use hickory_resolver::net::runtime::TokioRuntimeProvider;
use hickory_resolver::net::{DnsError, NetError};
use hickory_resolver::proto::op::ResponseCode;
use hickory_resolver::proto::rr::{Name, RecordType};
use hickory_resolver::system_conf::read_system_conf;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::failed;
use super::tcp::milliseconds;
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "UPPERCASE")]
#[ts(export)]
pub enum DnsKind {
    A,
    Aaaa,
    Cname,
    Mx,
    Ns,
    Txt,
    Soa,
    Srv,
    Caa,
    Ptr,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct DnsRecord {
    pub name: String,
    pub kind: String,
    /// Durée de validité, en secondes.
    pub ttl: u32,
    pub value: String,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct DnsAnswer {
    /// Serveurs interrogés.
    pub servers: Vec<String>,
    pub milliseconds: f64,
    /// `false` : le nom lui-même n'existe pas. Il peut aussi exister sans enregistrement de ce type.
    pub exists: bool,
    pub records: Vec<DnsRecord>,
}

fn question(name: &str, kind: DnsKind) -> AppResult<(Name, RecordType)> {
    let name = name.trim();
    if kind == DnsKind::Ptr
        && let Ok(address) = name.parse::<IpAddr>()
    {
        return Ok((Name::from(address), RecordType::PTR));
    }
    let wrong = || AppError::invalid("Ce nom de domaine n'est pas valide.");
    if name.is_empty() || name.len() > 253 || name.contains(char::is_whitespace) {
        return Err(wrong());
    }
    let mut parsed = Name::from_utf8(name).map_err(|_| wrong())?;
    // Un nom complet : le domaine de recherche de cette machine n'y est pas ajouté.
    if name.contains('.') {
        parsed.set_fqdn(true);
    }
    let kind = match kind {
        DnsKind::A => RecordType::A,
        DnsKind::Aaaa => RecordType::AAAA,
        DnsKind::Cname => RecordType::CNAME,
        DnsKind::Mx => RecordType::MX,
        DnsKind::Ns => RecordType::NS,
        DnsKind::Txt => RecordType::TXT,
        DnsKind::Soa => RecordType::SOA,
        DnsKind::Srv => RecordType::SRV,
        DnsKind::Caa => RecordType::CAA,
        DnsKind::Ptr => RecordType::PTR,
    };
    Ok((parsed, kind))
}

/// Serveurs interrogés, et de quoi les interroger.
fn resolver(server: Option<IpAddr>, port: u16) -> AppResult<(Vec<String>, TokioResolver)> {
    let broken =
        || failed("La configuration DNS de cette machine est illisible.").action("Indiquez un serveur DNS.");
    let (config, mut options) = match server {
        Some(server) => {
            let mut config = NameServerConfig::udp_and_tcp(server);
            for connection in &mut config.connections {
                connection.port = port;
            }
            (ResolverConfig::from_parts(None, Vec::new(), vec![config]), ResolverOpts::default())
        }
        None => read_system_conf().map_err(|_| broken())?,
    };
    options.timeout = Duration::from_secs(3);
    options.attempts = 2;
    options.cache_size = 0;
    let mut servers: Vec<_> = config.name_servers().iter().map(|server| server.ip.to_string()).collect();
    servers.dedup();
    let builder = TokioResolver::builder_with_config(config, TokioRuntimeProvider::default());
    Ok((servers, builder.with_options(options).build().map_err(|_| broken())?))
}

pub async fn lookup(name: &str, kind: DnsKind, server: Option<&str>) -> AppResult<DnsAnswer> {
    let server = server
        .map(str::trim)
        .filter(|server| !server.is_empty())
        .map(|server| server.parse::<IpAddr>())
        .transpose()
        .map_err(|_| AppError::invalid("Le serveur DNS s'indique par son adresse IP."))?;
    ask(name, kind, server, 53).await
}

async fn ask(name: &str, kind: DnsKind, server: Option<IpAddr>, port: u16) -> AppResult<DnsAnswer> {
    let (name, kind) = question(name, kind)?;
    let (servers, resolver) = resolver(server, port)?;
    let start = Instant::now();
    let result = resolver.lookup(name, kind).await;
    let milliseconds = milliseconds(start);
    let (exists, records) = match result {
        Ok(found) => {
            let records = found.answers().iter().map(|record| DnsRecord {
                name: record.name.to_utf8(),
                kind: record.record_type().to_string(),
                ttl: record.ttl,
                value: record.data.to_string(),
            });
            (true, records.collect())
        }
        Err(NetError::Dns(DnsError::NoRecordsFound(answer))) => match answer.response_code {
            ResponseCode::NXDomain => (false, Vec::new()),
            ResponseCode::NoError => (true, Vec::new()),
            code => {
                return Err(failed("Le serveur DNS a refusé cette question.").detail(code.to_string()));
            }
        },
        Err(NetError::Timeout | NetError::NoConnections | NetError::Io(_)) => {
            return Err(failed("Le serveur DNS ne répond pas.")
                .action("Vérifiez votre réseau ou votre VPN, ou essayez un autre serveur."));
        }
        Err(_) => return Err(failed("La réponse du serveur DNS est inutilisable.")),
    };
    Ok(DnsAnswer { servers, milliseconds, exists, records })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::UdpSocket;

    #[test]
    fn une_adresse_se_cherche_a_l_envers() {
        let (name, _) = question("192.0.2.5", DnsKind::Ptr).unwrap();
        assert_eq!(name.to_ascii(), "5.2.0.192.in-addr.arpa.");
        let (name, _) = question("exemple.fr", DnsKind::A).unwrap();
        assert!(name.is_fqdn());
        assert!(question("a b", DnsKind::A).is_err());
        assert!(question(" ", DnsKind::Mx).is_err());
    }

    /// Répond à la question reçue avec ce code et ces octets de réponse.
    async fn server(code: u8, answers: u8, tail: &'static [u8]) -> u16 {
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let port = socket.local_addr().unwrap().port();
        tokio::spawn(async move {
            let mut buffer = [0; 512];
            loop {
                let (_, from) = socket.recv_from(&mut buffer).await.unwrap();
                let mut end = 12;
                while buffer[end] != 0 {
                    end += 1 + usize::from(buffer[end]);
                }
                let mut reply = buffer[..end + 5].to_vec();
                reply[2..4].copy_from_slice(&[0x81, 0x80 | code]);
                reply[6..12].copy_from_slice(&[0, answers, 0, 0, 0, 0]);
                reply.extend_from_slice(tail);
                socket.send_to(&reply, from).await.unwrap();
            }
        });
        port
    }

    #[tokio::test]
    async fn les_enregistrements_et_les_absences_sont_distingues() {
        let local = Some("127.0.0.1".parse().unwrap());
        const ANSWER: &[u8] = &[0xc0, 12, 0, 1, 0, 1, 0, 0, 1, 44, 0, 4, 192, 0, 2, 7];
        let found = ask("web.exemple", DnsKind::A, local, server(0, 1, ANSWER).await).await.unwrap();
        assert_eq!((found.records[0].value.as_str(), found.records[0].ttl), ("192.0.2.7", 300));
        assert_eq!(found.records[0].kind, "A");
        let absent = ask("absent.exemple", DnsKind::A, local, server(3, 0, &[]).await).await.unwrap();
        assert!(!absent.exists);
        let empty = ask("web.exemple", DnsKind::Mx, local, server(0, 0, &[]).await).await.unwrap();
        assert!(empty.exists && empty.records.is_empty());
        assert!(lookup("a.fr", DnsKind::A, Some("dns.exemple")).await.is_err());
    }
}
