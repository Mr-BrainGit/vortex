//! Certificats présentés par un service TLS, et l'avis de ce système sur eux.

use std::fmt;
use std::sync::{Arc, Mutex, Once, PoisonError};
use std::time::Duration;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, ring};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, ClientConfig, DigitallySignedStruct, SignatureScheme};
use rustls_platform_verifier::Verifier;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use ts_rs::TS;
use x509_parser::prelude::*;
use x509_parser::public_key::PublicKey;

use super::failed;
use super::probe::ProbeOutcome;
use super::tcp::reach;
use crate::error::{AppError, AppResult};

const WAIT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TlsCertificate {
    pub subject: String,
    pub issuer: String,
    pub serial: String,
    /// Secondes depuis 1970.
    #[ts(type = "number")]
    pub not_before: i64,
    #[ts(type = "number")]
    pub not_after: i64,
    pub key: String,
    pub signature: String,
    /// Noms et adresses couverts.
    pub names: Vec<String>,
    pub sha256: String,
    pub authority: bool,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct TlsReport {
    pub address: String,
    pub protocol: String,
    pub cipher: String,
    /// Pourquoi ce système refuse ce certificat. `null` s'il l'accepte.
    pub problem: Option<String>,
    /// Dans l'ordre d'envoi : le serveur d'abord, puis ses autorités.
    pub certificates: Vec<TlsCertificate>,
}

/// Bibliothèque de chiffrement de toutes les connexions TLS de Vortex.
pub fn provider() -> Arc<CryptoProvider> {
    static ONCE: Once = Once::new();
    // `ring` sert déjà à SSH. Une seconde bibliothèque de chiffrement n'apporterait que l'échange de
    // clés post-quantique, sans utilité pour un outil de diagnostic.
    #[expect(deprecated, reason = "seul l'échange post-quantique manque")]
    let provider = ring::default_provider();
    ONCE.call_once(|| drop(provider.clone().install_default()));
    Arc::new(provider)
}

/// Retient l'avis du système au lieu de couper : c'est lui que l'utilisateur vient chercher.
/// Réservé à cet outil, qui n'envoie ni ne lit aucune donnée après la poignée de main.
struct Witness {
    system: Verifier,
    opinion: Mutex<Option<rustls::Error>>,
}

impl fmt::Debug for Witness {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Witness")
    }
}

impl ServerCertVerifier for Witness {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let opinion = self.system.verify_server_cert(end_entity, intermediates, name, ocsp, now).err();
        *self.opinion.lock().unwrap_or_else(PoisonError::into_inner) = opinion;
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.system.verify_tls12_signature(message, certificate, signed)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.system.verify_tls13_signature(message, certificate, signed)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.system.supported_verify_schemes()
    }
}

/// Avis du système, en clair.
pub fn explain(error: &rustls::Error) -> String {
    use CertificateError as E;
    let rustls::Error::InvalidCertificate(error) = error else {
        return "Ce système n'a pas pu vérifier ce certificat.".into();
    };
    match error {
        E::Expired | E::ExpiredContext { .. } => "Ce certificat a expiré.",
        E::NotValidYet | E::NotValidYetContext { .. } => "Ce certificat n'est pas encore valable.",
        E::Revoked => "Ce certificat a été révoqué par son autorité.",
        E::UnknownIssuer => "L'autorité qui l'a signé n'est pas reconnue par ce système.",
        E::NotValidForName | E::NotValidForNameContext { .. } => "Ce certificat ne couvre pas ce nom d'hôte.",
        E::BadSignature => "La signature de ce certificat est fausse.",
        // macOS donne sa propre explication, suivie d'un code.
        E::Other(reason) => {
            let reason = reason.to_string();
            let text = reason.rsplit_once(": -").map_or(reason.as_str(), |(text, _)| text);
            return format!("Ce système refuse ce certificat : {}", text.trim());
        }
        _ => "Ce système refuse ce certificat.",
    }
    .into()
}

pub(super) fn describe(der: &[u8]) -> Option<TlsCertificate> {
    let (_, certificate) = X509Certificate::from_der(der).ok()?;
    let key = match certificate.public_key().parsed() {
        Ok(PublicKey::RSA(key)) => format!("RSA {} bits", key.key_size()),
        Ok(PublicKey::EC(point)) => match point.key_size() {
            // La taille lue est celle du point, arrondie à l'octet.
            528 => "ECDSA P-521".into(),
            size => format!("ECDSA P-{size}"),
        },
        _ => algorithm(&certificate.public_key().algorithm.algorithm),
    };
    let names = certificate.subject_alternative_name().ok().flatten();
    let names = names.map(|names| {
        let names = names.value.general_names.iter();
        names
            .filter_map(|name| match name {
                GeneralName::DNSName(name) => Some((*name).to_owned()),
                GeneralName::IPAddress(bytes) => match *bytes {
                    [a, b, c, d] => Some(std::net::Ipv4Addr::new(*a, *b, *c, *d).to_string()),
                    bytes => Some(std::net::Ipv6Addr::from(<[u8; 16]>::try_from(bytes).ok()?).to_string()),
                },
                _ => None,
            })
            .collect()
    });
    let hex = |bytes: &[u8]| data_encoding::HEXUPPER.encode(bytes);
    let pairs = |text: String| {
        let pairs: Vec<_> = text.as_bytes().chunks(2).map(|pair| String::from_utf8_lossy(pair)).collect();
        pairs.join(":")
    };
    Some(TlsCertificate {
        subject: certificate.subject().to_string(),
        issuer: certificate.issuer().to_string(),
        serial: pairs(hex(certificate.raw_serial())),
        not_before: certificate.validity().not_before.timestamp(),
        not_after: certificate.validity().not_after.timestamp(),
        key,
        signature: algorithm(&certificate.signature_algorithm.algorithm),
        names: names.unwrap_or_default(),
        sha256: pairs(hex(&Sha256::digest(der))),
        authority: certificate.is_ca(),
    })
}

fn algorithm(oid: &x509_parser::der_parser::Oid<'_>) -> String {
    let id = oid.to_id_string();
    match id.as_str() {
        "1.2.840.113549.1.1.5" => "RSA avec SHA-1".into(),
        "1.2.840.113549.1.1.11" => "RSA avec SHA-256".into(),
        "1.2.840.113549.1.1.12" => "RSA avec SHA-384".into(),
        "1.2.840.113549.1.1.13" => "RSA avec SHA-512".into(),
        "1.2.840.113549.1.1.10" => "RSA-PSS".into(),
        "1.2.840.10045.4.3.2" => "ECDSA avec SHA-256".into(),
        "1.2.840.10045.4.3.3" => "ECDSA avec SHA-384".into(),
        "1.2.840.10045.4.3.4" => "ECDSA avec SHA-512".into(),
        "1.3.101.112" => "Ed25519".into(),
        _ => id,
    }
}

pub async fn inspect(host: &str, port: u16) -> AppResult<TlsReport> {
    let provider = provider();
    let refused = |error: rustls::Error| {
        failed("Ce système ne peut pas vérifier de certificat.").detail(error.to_string())
    };
    let witness = Arc::new(Witness {
        system: Verifier::new(provider.clone()).map_err(refused)?,
        opinion: Mutex::default(),
    });
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(refused)?
        .dangerous()
        .with_custom_certificate_verifier(witness.clone())
        .with_no_client_auth();
    let name = ServerName::try_from(host.to_owned())
        .map_err(|_| AppError::invalid("Ce nom d'hôte ne peut pas figurer dans un certificat."))?;

    let (stream, address) = reach(host, port, WAIT).await?.map_err(|outcome| {
        failed(match outcome {
            ProbeOutcome::Refused => "Ce service refuse la connexion sur ce port.",
            ProbeOutcome::TimedOut => "Ce service ne répond pas à temps.",
            _ => "Ce service est injoignable.",
        })
        .action("Vérifiez l'hôte, le port et votre réseau.")
    })?;
    let stream = timeout(WAIT, TlsConnector::from(Arc::new(config)).connect(name, stream))
        .await
        .map_err(|_| {
            failed("Ce service ne répond pas en TLS.").action("Vérifiez que ce port attend du TLS.")
        })?
        .map_err(|error| {
            let alert = error.get_ref().and_then(|error| error.downcast_ref::<rustls::Error>());
            let old =
                matches!(alert, Some(rustls::Error::AlertReceived(_) | rustls::Error::PeerIncompatible(_)));
            let (message, action) = if old {
                (
                    "Ce service refuse TLS 1.2 et TLS 1.3 tels que Vortex les propose.",
                    "Il n'accepte peut-être que d'anciennes versions, ou demande un certificat client.",
                )
            } else {
                ("Ce service ne parle pas TLS sur ce port.", "Vérifiez le port, souvent 443.")
            };
            let failure = failed(message).action(action);
            match alert {
                Some(alert) => failure.detail(alert.to_string()),
                None => failure,
            }
        })?;

    let (_, session) = stream.get_ref();
    let protocol = match session.protocol_version() {
        Some(rustls::ProtocolVersion::TLSv1_3) => "TLS 1.3",
        Some(rustls::ProtocolVersion::TLSv1_2) => "TLS 1.2",
        _ => "TLS",
    };
    let cipher = session.negotiated_cipher_suite().and_then(|suite| suite.suite().as_str());
    let certificates = session.peer_certificates().unwrap_or_default();
    let certificates: Vec<_> = certificates.iter().filter_map(|der| describe(der)).collect();
    if certificates.is_empty() {
        return Err(failed("Le certificat de ce service est illisible."));
    }
    let opinion = witness.opinion.lock().unwrap_or_else(PoisonError::into_inner);
    Ok(TlsReport {
        address: address.ip().to_string(),
        protocol: protocol.into(),
        cipher: cipher.unwrap_or_default().to_owned(),
        problem: opinion.as_ref().map(explain),
        certificates,
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use rustls::pki_types::PrivateKeyDer;
    use rustls::pki_types::pem::PemObject;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio_rustls::TlsAcceptor;

    /// Service TLS avec un certificat qu'aucun système ne connaît. Répond toujours la même page.
    pub async fn unknown_authority() -> Option<u16> {
        let dir = tempfile::tempdir().unwrap();
        let (key, certificate) = (dir.path().join("key"), dir.path().join("cert"));
        let made = std::process::Command::new("openssl")
            .args(["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "30", "-subj", "/CN=essai"])
            .args(["-addext", "subjectAltName=DNS:localhost,IP:127.0.0.1", "-keyout"])
            .arg(&key)
            .arg("-out")
            .arg(&certificate)
            .output();
        if !made.is_ok_and(|made| made.status.success()) {
            eprintln!("openssl absent : test sans effet");
            return None;
        }
        let chain = vec![CertificateDer::from_pem_file(&certificate).unwrap()];
        let config = rustls::ServerConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(chain, PrivateKeyDer::from_pem_file(&key).unwrap())
            .unwrap();
        let acceptor = TlsAcceptor::from(Arc::new(config));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                if let Ok(mut stream) = acceptor.accept(stream).await {
                    let _ = stream.read(&mut [0; 1024]).await;
                    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok").await;
                }
            }
        });
        Some(port)
    }

    #[tokio::test]
    async fn un_certificat_refuse_est_montre_avec_sa_raison() {
        let Some(port) = unknown_authority().await else { return };
        let report = inspect("localhost", port).await.unwrap();
        assert_eq!(report.protocol, "TLS 1.3");
        assert!(report.problem.is_some());
        let [certificate] = &report.certificates[..] else { panic!("un seul certificat") };
        assert_eq!((certificate.subject.as_str(), certificate.key.as_str()), ("CN=essai", "RSA 2048 bits"));
        assert_eq!(certificate.names, ["localhost", "127.0.0.1"]);
        assert_eq!(certificate.signature, "RSA avec SHA-256");
        assert_eq!(certificate.sha256.len(), 95);
        assert!(certificate.not_after - certificate.not_before == 30 * 86_400);
    }

    #[tokio::test]
    async fn un_service_sans_tls_est_signale() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            stream.write_all(b"SSH-2.0-essai\r\n").await.unwrap();
        });
        assert!(inspect("127.0.0.1", port).await.unwrap_err().message.contains("ne parle pas TLS"));
        assert!(inspect("127.0.0.1", 1).await.unwrap_err().message.contains("refuse la connexion"));
    }
}
