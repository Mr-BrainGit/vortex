//! Outils réseau. Chacun part d'une demande de l'utilisateur et peut être arrêté.

pub mod dns;
pub mod http;
pub mod ports;
pub mod probe;
pub mod route;
pub mod runs;
pub mod tcp;
pub mod tls;
pub mod trust;
pub mod whois;

use std::net::SocketAddr;

use crate::error::{AppError, AppResult, ErrorCode};

pub fn failed(message: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::NetworkFailed, message)
}

/// Adresses d'un hôte, dans l'ordre choisi par le système.
pub async fn resolve(host: &str, port: u16) -> AppResult<Vec<SocketAddr>> {
    let unknown = || {
        failed(format!("« {host} » est introuvable."))
            .action("Vérifiez son orthographe, votre DNS ou votre VPN.")
    };
    let found = tokio::net::lookup_host((host, port)).await.map_err(|_| unknown())?;
    let mut addresses: Vec<SocketAddr> = Vec::new();
    for address in found {
        if !addresses.contains(&address) {
            addresses.push(address);
        }
    }
    if addresses.is_empty() { Err(unknown()) } else { Ok(addresses) }
}

/// Texte reçu du réseau : les caractères de contrôle deviennent visibles au lieu d'agir.
pub fn readable(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        for c in chunk.valid().chars() {
            match c {
                '\r' => {}
                '\n' | '\t' => out.push(c),
                c if c.is_control() => out.push_str(&format!("\\x{:02x}", c as u32)),
                c => out.push(c),
            }
        }
        for byte in chunk.invalid() {
            out.push_str(&format!("\\x{byte:02x}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_octets_illisibles_deviennent_visibles() {
        assert_eq!(readable(b"SSH-2.0\r\n\x1b[31m\xff\x00"), "SSH-2.0\n\\x1b[31m\\xff\\x00");
        assert_eq!(readable("été".as_bytes()), "été");
    }
}
