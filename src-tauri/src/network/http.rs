//! Client HTTP. Un certificat refusé par le système arrête la requête, sans exception possible.
//! Ni l'adresse, ni les en-têtes, ni le corps ne sont journalisés ou enregistrés.

use std::error::Error;
use std::time::{Duration, Instant};

use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use reqwest::{Client, Method, Url, redirect};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::tcp::milliseconds;
use super::{failed, tls};
use crate::error::{AppError, AppResult};
use crate::secret::Secret;

const MAX_BODY: usize = 2 * 1024 * 1024;
const WAIT: Duration = Duration::from_secs(60);

#[derive(Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    /// Une valeur porte souvent un jeton.
    pub headers: Vec<(String, Secret)>,
    pub body: Option<Secret>,
    pub follow_redirects: bool,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct HttpResponse {
    /// Adresse finale, après les redirections.
    pub url: String,
    pub version: String,
    pub status: u16,
    pub reason: String,
    pub headers: Vec<(String, String)>,
    /// `null` pour un contenu qui n'est pas du texte.
    pub body: Option<String>,
    /// Octets reçus, une fois décompressés.
    pub size: u32,
    /// La suite n'a pas été lue.
    pub truncated: bool,
    pub milliseconds: f64,
}

fn address(text: &str) -> AppResult<Url> {
    let text = text.trim();
    let text = if text.contains("://") { text.to_owned() } else { format!("https://{text}") };
    let url = Url::parse(&text).map_err(|_| AppError::invalid("Cette adresse n'est pas valide."))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(AppError::invalid("Seules les adresses http et https sont acceptées."));
    }
    Ok(url)
}

fn headers(given: &[(String, Secret)]) -> AppResult<HeaderMap> {
    let mut headers = HeaderMap::new();
    for (name, value) in given {
        let name = name.trim();
        let wrong = || AppError::invalid(format!("L'en-tête « {name} » n'est pas valide."));
        let key = HeaderName::from_bytes(name.as_bytes()).map_err(|_| wrong())?;
        let mut value = HeaderValue::from_str(value.expose().trim()).map_err(|_| wrong())?;
        value.set_sensitive(true);
        headers.append(key, value);
    }
    Ok(headers)
}

/// Les redirections ne quittent jamais https pour http : un jeton partirait en clair.
fn redirects(follow: bool) -> redirect::Policy {
    if !follow {
        return redirect::Policy::none();
    }
    redirect::Policy::custom(|attempt| {
        let secure = attempt.previous().last().is_some_and(|url| url.scheme() == "https");
        if attempt.previous().len() > 10 {
            attempt.error("trop de redirections")
        } else if secure && attempt.url().scheme() != "https" {
            attempt.stop()
        } else {
            attempt.follow()
        }
    })
}

/// Refus du certificat, s'il est la cause de l'échec. Une erreur d'entrée-sortie cache celle qu'elle
/// enveloppe à `source` : elle est ouverte à part.
fn certificate_refusal(error: &reqwest::Error) -> Option<&rustls::Error> {
    let mut cause = error.source();
    while let Some(current) = cause {
        if let Some(refusal @ rustls::Error::InvalidCertificate(_)) = current.downcast_ref() {
            return Some(refusal);
        }
        let wrapped = current.downcast_ref::<std::io::Error>().and_then(std::io::Error::get_ref);
        cause = match wrapped {
            Some(wrapped) => Some(wrapped),
            None => current.source(),
        };
    }
    None
}

fn explain(error: &reqwest::Error) -> AppError {
    if let Some(refusal) = certificate_refusal(error) {
        return failed(format!("La requête n'est pas partie. {}", tls::explain(refusal)))
            .action("L'outil « Certificats TLS » en montre le détail.");
    }
    if error.is_timeout() {
        failed("Ce service n'a pas répondu à temps.")
    } else if error.is_redirect() {
        failed("Ce service redirige sans fin.")
    } else if error.is_connect() {
        failed("Ce service est injoignable.").action("Vérifiez l'adresse, le port et votre réseau.")
    } else {
        failed("La réponse de ce service est inutilisable.")
    }
}

fn text(bytes: &[u8], kind: Option<&str>) -> Option<String> {
    if bytes.contains(&0) {
        return None;
    }
    let label = kind.and_then(|kind| {
        let (_, label) = kind.split_once("charset=")?;
        Some(label.split(';').next()?.trim().trim_matches('"').to_owned())
    });
    let charset = label.and_then(|label| encoding_rs::Encoding::for_label(label.as_bytes()));
    Some(charset.unwrap_or(encoding_rs::UTF_8).decode(bytes).0.into_owned())
}

pub async fn send(request: HttpRequest) -> AppResult<HttpResponse> {
    let url = address(&request.url)?;
    let method = Method::from_bytes(request.method.trim().to_ascii_uppercase().as_bytes())
        .map_err(|_| AppError::invalid("Cette méthode HTTP n'est pas valide."))?;
    tls::provider();
    let client = Client::builder()
        .user_agent(concat!("Vortex/", env!("CARGO_PKG_VERSION")))
        .redirect(redirects(request.follow_redirects))
        .referer(false)
        .timeout(WAIT)
        .build()
        .map_err(|_| failed("Le client HTTP n'a pas pu démarrer."))?;
    let mut builder = client.request(method, url).headers(headers(&request.headers)?);
    if let Some(body) = request.body.filter(|body| !body.is_empty()) {
        builder = builder.body(body.expose().to_owned());
    }
    let start = Instant::now();
    let mut response = builder.send().await.map_err(|error| explain(&error))?;
    let mut body = Vec::new();
    let mut truncated = false;
    while let Some(chunk) = response.chunk().await.map_err(|error| explain(&error))? {
        body.extend_from_slice(&chunk);
        if body.len() > MAX_BODY {
            body.truncate(MAX_BODY);
            truncated = true;
            break;
        }
    }
    let status = response.status();
    let kind = response.headers().get(CONTENT_TYPE).and_then(|value| value.to_str().ok());
    Ok(HttpResponse {
        body: text(&body, kind),
        size: u32::try_from(body.len()).unwrap_or(u32::MAX),
        truncated,
        milliseconds: milliseconds(start),
        url: response.url().to_string(),
        version: format!("{:?}", response.version()),
        status: status.as_u16(),
        reason: status.canonical_reason().unwrap_or_default().to_owned(),
        headers: response
            .headers()
            .iter()
            .map(|(name, value)| (name.to_string(), String::from_utf8_lossy(value.as_bytes()).into_owned()))
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn request(url: String) -> HttpRequest {
        HttpRequest { method: "get".into(), url, headers: Vec::new(), body: None, follow_redirects: true }
    }

    /// Sert une réponse par connexion et rend ce qu'il a reçu.
    async fn serve(replies: Vec<Vec<u8>>) -> (u16, tokio::task::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let work = tokio::spawn(async move {
            let mut received = Vec::new();
            for reply in replies {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut buffer = vec![0; 4096];
                let count = stream.read(&mut buffer).await.unwrap();
                received.push(String::from_utf8_lossy(&buffer[..count]).into_owned());
                stream.write_all(&reply).await.unwrap();
            }
            received
        });
        (port, work)
    }

    #[tokio::test]
    async fn une_requete_suit_les_redirections_et_rend_la_reponse() {
        let (port, received) = serve(vec![
            b"HTTP/1.1 302 Found\r\nlocation: /b\r\nconnection: close\r\ncontent-length: 0\r\n\r\n".to_vec(),
            b"HTTP/1.1 200 OK\r\ncontent-type: text/plain; charset=iso-8859-1\r\nconnection: close\r\n\r\ncaf\xe9".to_vec(),
        ])
        .await;
        let mut request = request(format!("http://127.0.0.1:{port}/a"));
        request.headers.push(("X-Essai".into(), Secret::new("jeton")));
        let response = send(request).await.unwrap();
        assert_eq!((response.status, response.body.as_deref()), (200, Some("café")));
        assert!(response.url.ends_with("/b"));
        assert!(received.await.unwrap()[0].contains("x-essai: jeton"));
    }

    #[tokio::test]
    async fn une_reponse_enorme_ou_binaire_reste_maitrisee() {
        let mut big = b"HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n".to_vec();
        big.resize(MAX_BODY + 100_000, b'a');
        let binary = b"HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n\x00\x01".to_vec();
        let (port, _) = serve(vec![big, binary]).await;
        let response = send(request(format!("http://127.0.0.1:{port}/"))).await.unwrap();
        assert!(response.truncated && response.size as usize == MAX_BODY);
        let response = send(request(format!("http://127.0.0.1:{port}/"))).await.unwrap();
        assert_eq!((response.body, response.size), (None, 2));
    }

    #[tokio::test]
    async fn un_certificat_inconnu_arrete_la_requete() {
        let Some(port) = tls::tests::unknown_authority().await else { return };
        let error = send(request(format!("https://localhost:{port}/"))).await.unwrap_err();
        assert!(error.message.starts_with("La requête n'est pas partie"), "{error:?}");
    }

    #[test]
    fn les_saisies_invalides_sont_refusees() {
        assert_eq!(address("exemple.fr/a").unwrap().as_str(), "https://exemple.fr/a");
        assert!(address("file:///etc/passwd").is_err());
        assert!(address("http://").is_err());
        assert!(headers(&[("X-A".into(), Secret::new("a\r\nX-B: c"))]).is_err());
        assert!(headers(&[("X A".into(), Secret::new("a"))]).is_err());
    }
}
