//! Certificat d'un serveur auquel on se connecte. Celui que le système refuse n'est accepté qu'après avoir
//! été montré, et pour ce serveur seulement. Avant cet accord, rien n'est envoyé.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
use rustls_platform_verifier::Verifier;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

use super::failed;
use super::tls::{describe, explain, provider};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::ssh::Stream;
use crate::ssh::dialogue::{Answer, Dialogue, Question, Stop, unexpected};
use crate::storage::{Database, Hop};

/// Suit l'avis du système, sauf pour le certificat que l'utilisateur a accepté.
pub struct Guard {
    system: Verifier,
    trusted: Mutex<Option<String>>,
    refused: Mutex<Option<(CertificateDer<'static>, String)>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Guard {
    pub fn new(database: &Database, hop: &Hop) -> AppResult<Arc<Self>> {
        let system = Verifier::new(provider()).map_err(unavailable)?;
        let trusted = database.trusted_certificate(&hop.host, hop.port)?;
        Ok(Arc::new(Self { system, trusted: Mutex::new(trusted), refused: Mutex::default() }))
    }

    pub fn config(self: &Arc<Self>) -> AppResult<ClientConfig> {
        Ok(ClientConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .map_err(unavailable)?
            .dangerous()
            .with_custom_certificate_verifier(self.clone())
            .with_no_client_auth())
    }

    /// Après un échec, montre le certificat s'il en est la cause. `true` : accepté, il faut recommencer.
    pub async fn ask(&self, database: &Database, dialogue: &Dialogue, hop: &Hop) -> Result<bool, Stop> {
        let Some((der, problem)) = lock(&self.refused).take() else { return Ok(false) };
        let Some(certificate) = describe(&der) else {
            return Err(failed("Le certificat de ce serveur est illisible.").into());
        };
        let sha256 = certificate.sha256.clone();
        let changed = lock(&self.trusted).is_some();
        let question = Question::Certificate {
            server: hop.name.clone(),
            address: format!("{}:{}", hop.host, hop.port),
            problem,
            changed,
            certificate: Box::new(certificate),
        };
        match dialogue.ask(question).await? {
            Answer::Trust => {}
            _ => return Err(unexpected()),
        }
        database.trust_certificate(&hop.host, hop.port, &sha256)?;
        *lock(&self.trusted) = Some(sha256);
        Ok(true)
    }
}

fn unavailable(error: rustls::Error) -> AppError {
    failed("Ce système ne peut pas vérifier de certificat.").detail(error.to_string())
}

/// Établit TLS avec le serveur, sous la surveillance de `guard`.
pub async fn secure(
    stream: Box<dyn Stream>,
    guard: &Arc<Guard>,
    hop: &Hop,
) -> AppResult<TlsStream<Box<dyn Stream>>> {
    let name = ServerName::try_from(hop.host.clone())
        .map_err(|_| AppError::invalid("Ce nom d'hôte ne peut pas figurer dans un certificat."))?;
    let connector = TlsConnector::from(Arc::new(guard.config()?));
    connector.connect(name, stream).await.map_err(|_| {
        AppError::new(
            ErrorCode::SshUnreachable,
            format!("La protection TLS de « {} » n'a pas pu être établie.", hop.name),
        )
        .action("Vérifiez le certificat du serveur.")
    })
}

impl fmt::Debug for Guard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Guard")
    }
}

impl ServerCertVerifier for Guard {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        self.system.verify_server_cert(end_entity, intermediates, name, ocsp, now).or_else(|error| {
            let offered = describe(end_entity).map(|certificate| certificate.sha256);
            if offered.is_some() && offered == *lock(&self.trusted) {
                return Ok(ServerCertVerified::assertion());
            }
            *lock(&self.refused) = Some((end_entity.clone().into_owned(), explain(&error)));
            Err(error)
        })
    }

    // Toujours vérifiées : elles prouvent que le serveur détient la clé du certificat accepté.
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
