//! Whois : l'IANA désigne le registre compétent, puis le registre désigne parfois le bureau
//! d'enregistrement. Le protocole n'est pas chiffré, et chaque serveur voit le nom demandé.

use std::time::Duration;

use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::timeout;
use ts_rs::TS;

use super::failed;
use super::tcp::reach;
use crate::error::{AppError, AppResult};
use crate::storage::check_host;

const ROOT: &str = "whois.iana.org";
const PORT: u16 = 43;
const WAIT: Duration = Duration::from_secs(10);
const MAX_REPLY: u64 = 256 * 1024;

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct WhoisAnswer {
    pub server: String,
    pub text: String,
}

/// Nom en ASCII, seule forme que ces serveurs comprennent.
fn question(text: &str) -> AppResult<String> {
    let host = check_host(text)?;
    if host.contains(':') || host.contains('%') {
        return host
            .parse::<std::net::Ipv6Addr>()
            .map(|address| address.to_string())
            .map_err(|_| AppError::invalid("Cette adresse IP n'est pas valide."));
    }
    let url = reqwest::Url::parse(&format!("http://{host}/"));
    let name = url.ok().and_then(|url| url.host_str().map(str::to_owned));
    name.ok_or_else(|| AppError::invalid("Ce nom de domaine n'est pas valide."))
}

/// Serveur cité dans une réponse. Un autre port que celui de whois n'est pas suivi.
fn referral(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        let key = key.trim().to_ascii_lowercase();
        if !matches!(key.as_str(), "refer" | "whois server" | "registrar whois server" | "referralserver") {
            return None;
        }
        let value = value.trim().trim_start_matches("whois://").trim_end_matches('/');
        let value = value.strip_suffix(":43").unwrap_or(value);
        check_host(value).ok().filter(|host| !host.contains(':')).map(|host| host.to_ascii_lowercase())
    })
}

async fn ask(server: &str, port: u16, question: &str) -> AppResult<String> {
    let silent =
        || failed(format!("Le serveur whois « {server} » ne répond pas.")).action("Réessayez plus tard.");
    let work = async {
        let (mut stream, _) = reach(server, port, WAIT).await?.map_err(|_| silent())?;
        stream.write_all(format!("{question}\r\n").as_bytes()).await.map_err(|_| silent())?;
        let mut bytes = Vec::new();
        stream.take(MAX_REPLY).read_to_end(&mut bytes).await.map_err(|_| silent())?;
        // Certains registres répondent encore en Latin-1.
        let text = match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(error) => encoding_rs::WINDOWS_1252.decode(error.as_bytes()).0.into_owned(),
        };
        Ok(text.replace('\r', "").chars().filter(|c| *c == '\n' || *c == '\t' || !c.is_control()).collect())
    };
    timeout(WAIT, work).await.map_err(|_| silent())?
}

/// Du registre au bureau d'enregistrement. La réponse la plus précise vient en premier.
pub async fn lookup(text: &str) -> AppResult<Vec<WhoisAnswer>> {
    follow(text, ROOT, PORT).await
}

async fn follow(text: &str, root: &str, port: u16) -> AppResult<Vec<WhoisAnswer>> {
    let question = question(text)?;
    let mut answers: Vec<WhoisAnswer> = Vec::new();
    let mut server = root.to_owned();
    for _ in 0..3 {
        match ask(&server, port, &question).await {
            Ok(text) => {
                let next = referral(&text);
                answers.insert(0, WhoisAnswer { server: server.clone(), text });
                match next {
                    Some(next) if answers.iter().all(|answer| answer.server != next) => server = next,
                    _ => break,
                }
            }
            // Une réponse déjà obtenue reste utile.
            Err(_) if !answers.is_empty() => break,
            Err(error) => return Err(error),
        }
    }
    Ok(answers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn le_serveur_suivant_est_lu_avec_prudence() {
        assert_eq!(referral("domain: FR\nrefer:   whois.nic.fr\n").as_deref(), Some("whois.nic.fr"));
        assert_eq!(referral("ReferralServer: whois://whois.ripe.net:43").as_deref(), Some("whois.ripe.net"));
        assert_eq!(referral("Registrar WHOIS Server:\n"), None);
        assert_eq!(referral("refer: -oProxy\n"), None);
        assert_eq!(referral("refer: hote:8080\n"), None);
    }

    #[test]
    fn la_question_part_en_ascii() {
        assert_eq!(question("Bücher.example").unwrap(), "xn--bcher-kva.example");
        assert_eq!(question("192.0.2.1").unwrap(), "192.0.2.1");
        assert_eq!(question("2001:DB8::1").unwrap(), "2001:db8::1");
        assert!(question("a\r\nb").is_err());
    }

    #[tokio::test]
    async fn les_serveurs_sont_suivis_sans_boucler() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            for reply in ["refer: localhost\n", "Registrar WHOIS Server: 127.0.0.1\nNom : caf\u{e9}\n"] {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut line = [0; 12];
                stream.read_exact(&mut line).await.unwrap();
                assert_eq!(&line, b"exemple.fr\r\n");
                stream.write_all(&encoding_rs::WINDOWS_1252.encode(reply).0).await.unwrap();
            }
        });
        let answers = follow("exemple.fr", "127.0.0.1", port).await.unwrap();
        assert_eq!(answers.len(), 2);
        assert_eq!(answers[0].server, "localhost");
        assert!(answers[0].text.contains("café"));
    }
}
