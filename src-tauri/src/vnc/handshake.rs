//! Début d'un échange VNC : version, choix de la sécurité, TLS et mot de passe.

use std::io;
use std::sync::Arc;

use des::Des;
use des::cipher::{Array, BlockCipherEncrypt, KeyInit};
use rustls::pki_types::ServerName;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_rustls::TlsConnector;

use crate::error::{AppError, ErrorCode};
use crate::network::readable;
use crate::network::trust::Guard;
use crate::ssh::Stream;
use crate::storage::Hop;

const NONE: u8 = 1;
const PASSWORD: u8 = 2;
/// Extension VeNCrypt : elle ajoute TLS et les comptes.
const VENCRYPT: u8 = 19;
const ACCOUNT_IN_CLEAR: u32 = 256;
const X509_NONE: u32 = 260;
const X509_PASSWORD: u32 = 261;
const X509_ACCOUNT: u32 = 262;
/// Un serveur ne doit pas pouvoir remplir l'écran.
const MAX_REASON: u32 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    Nothing,
    /// Mot de passe seul, dont VNC n'utilise que les huit premiers caractères.
    Password,
    /// Utilisateur et mot de passe.
    Account,
}

pub enum Verdict {
    Accepted,
    Refused(String),
}

/// Serveur dont la sécurité est choisie, et TLS établi s'il le propose.
pub struct Peer {
    pub stream: Box<dyn Stream>,
    pub need: Need,
    pub encrypted: bool,
    /// Version 3.x convenue.
    minor: u16,
}

fn unreadable(hop: &Hop, detail: &str) -> AppError {
    AppError::new(ErrorCode::SshUnreachable, format!("« {} » ne répond pas comme un serveur VNC.", hop.name))
        .action("Vérifiez le port, souvent 5900 ou 5901.")
        .detail(detail)
}

/// Du meilleur au moins bon. `private` : un bastion SSH protège déjà le trajet.
fn choose(offered: &[u32], private: bool) -> Option<(u32, Need)> {
    let known = [(X509_PASSWORD, Need::Password), (X509_ACCOUNT, Need::Account), (X509_NONE, Need::Nothing)];
    let clear = private.then_some((ACCOUNT_IN_CLEAR, Need::Account));
    known.into_iter().chain(clear).find(|(kind, _)| offered.contains(kind))
}

pub enum Met {
    Peer(Peer),
    /// Aucune forme connue de VeNCrypt, mais le serveur propose aussi l'ancien mot de passe VNC. Comme le
    /// choix est déjà fait, il faut une autre connexion.
    Classic,
}

pub async fn meet(
    mut stream: Box<dyn Stream>,
    guard: &Arc<Guard>,
    hop: &Hop,
    private: bool,
    classic: bool,
) -> Result<Met, AppError> {
    let cut = |error: io::Error| unreadable(hop, &error.kind().to_string());
    let mut version = [0; 12];
    stream.read_exact(&mut version).await.map_err(cut)?;
    let minor = minor(&version).ok_or_else(|| unreadable(hop, "version inconnue"))?;
    stream.write_all(format!("RFB 003.{minor:03}\n").as_bytes()).await.map_err(cut)?;
    stream.flush().await.map_err(cut)?;

    let offered = if minor == 3 {
        // Cette version laisse le serveur choisir.
        vec![u8::try_from(stream.read_u32().await.map_err(cut)?).unwrap_or(u8::MAX)]
    } else {
        let mut offered = vec![0; usize::from(stream.read_u8().await.map_err(cut)?)];
        stream.read_exact(&mut offered).await.map_err(cut)?;
        offered
    };
    if offered.is_empty() || offered == [0] {
        let reason = reason(&mut stream).await.unwrap_or_default();
        return Err(super::refusal(hop, reason));
    }
    if minor > 3 && offered.contains(&VENCRYPT) && !classic {
        stream.write_u8(VENCRYPT).await.map_err(cut)?;
        stream.flush().await.map_err(cut)?;
        let kinds = vencrypt(&mut stream).await.map_err(cut)?;
        if let Some((kind, need)) = choose(&kinds, private) {
            stream.write_u32(kind).await.map_err(cut)?;
            stream.flush().await.map_err(cut)?;
            if kind == ACCOUNT_IN_CLEAR {
                return Ok(Met::Peer(Peer { stream, need, encrypted: false, minor }));
            }
            if stream.read_u8().await.map_err(cut)? != 1 {
                return Err(unreadable(hop, "TLS refusé"));
            }
            let stream = secure(stream, guard, hop).await?;
            return Ok(Met::Peer(Peer { stream, need, encrypted: true, minor }));
        }
        if offered.contains(&PASSWORD) || offered.contains(&NONE) {
            return Ok(Met::Classic);
        }
        return Err(unsupported(hop, &kinds));
    }
    let (kind, need) = if offered.contains(&PASSWORD) {
        (PASSWORD, Need::Password)
    } else if offered.contains(&NONE) {
        (NONE, Need::Nothing)
    } else {
        return Err(unsupported(hop, &offered.iter().map(|&kind| u32::from(kind)).collect::<Vec<_>>()));
    };
    if minor > 3 {
        stream.write_u8(kind).await.map_err(cut)?;
        stream.flush().await.map_err(cut)?;
    }
    Ok(Met::Peer(Peer { stream, need, encrypted: false, minor }))
}

fn unsupported(hop: &Hop, offered: &[u32]) -> AppError {
    let offered: Vec<_> = offered.iter().take(20).map(u32::to_string).collect();
    AppError::new(
        ErrorCode::SshProtocol,
        format!("« {} » demande une identification que Vortex ne connaît pas.", hop.name),
    )
    .action("Autorisez sur ce serveur un mot de passe VNC. Sur un Mac : Partage d'écran, réglages de l'ordinateur.")
    .detail(format!("types VNC proposés : {}", offered.join(", ")))
}

/// Version à utiliser : 3.3, 3.7 ou 3.8. Les numéros plus récents acceptent tous 3.8.
fn minor(version: &[u8; 12]) -> Option<u16> {
    let text = std::str::from_utf8(version).ok()?.strip_prefix("RFB ")?.strip_suffix('\n')?;
    let (major, minor) = text.split_once('.')?;
    match (major.parse::<u16>().ok()?, minor.parse::<u16>().ok()?) {
        (3, 0..=6) => Some(3),
        (3, 7) => Some(7),
        (3.., _) => Some(8),
        _ => None,
    }
}

async fn vencrypt(stream: &mut Box<dyn Stream>) -> io::Result<Vec<u32>> {
    let version = [stream.read_u8().await?, stream.read_u8().await?];
    if version < [0, 2] {
        return Err(io::ErrorKind::Unsupported.into());
    }
    stream.write_all(&[0, 2]).await?;
    stream.flush().await?;
    if stream.read_u8().await? != 0 {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let mut kinds = Vec::new();
    for _ in 0..stream.read_u8().await? {
        kinds.push(stream.read_u32().await?);
    }
    Ok(kinds)
}

async fn secure(stream: Box<dyn Stream>, guard: &Arc<Guard>, hop: &Hop) -> Result<Box<dyn Stream>, AppError> {
    let name = ServerName::try_from(hop.host.clone())
        .map_err(|_| AppError::invalid("Ce nom d'hôte ne peut pas figurer dans un certificat."))?;
    let connector = TlsConnector::from(Arc::new(guard.config()?));
    let stream = connector.connect(name, stream).await.map_err(|_| {
        AppError::new(
            ErrorCode::SshUnreachable,
            format!("La protection TLS de « {} » n'a pas pu être établie.", hop.name),
        )
        .action("Vérifiez le certificat du serveur VNC.")
    })?;
    Ok(Box::new(stream))
}

async fn reason(stream: &mut Box<dyn Stream>) -> io::Result<String> {
    let length = stream.read_u32().await?.min(MAX_REASON);
    let mut text = vec![0; length as usize];
    stream.read_exact(&mut text).await?;
    Ok(readable(&text))
}

/// Le serveur ne veut plus d'essais pour l'instant : insister prolongerait l'attente.
pub fn blocked(reason: &str) -> bool {
    reason.to_ascii_lowercase().contains("too many")
}

impl Peer {
    pub async fn identify(&mut self, user: &str, password: &str) -> Result<Verdict, AppError> {
        let cut = |error: io::Error| {
            AppError::new(ErrorCode::SshUnreachable, "Le serveur VNC a coupé pendant l'identification.")
                .action("Réessayez dans un instant.")
                .detail(error.kind().to_string())
        };
        self.answer(user, password).await.map_err(cut)
    }

    async fn answer(&mut self, user: &str, password: &str) -> io::Result<Verdict> {
        let stream = &mut self.stream;
        match self.need {
            // Avant 3.8, ce cas n'a pas de réponse.
            Need::Nothing if self.minor < 8 => return Ok(Verdict::Accepted),
            Need::Nothing => {}
            Need::Password => {
                let mut challenge = [0; 16];
                stream.read_exact(&mut challenge).await?;
                stream.write_all(&response(password, challenge)).await?;
            }
            Need::Account => {
                let mut message = Vec::with_capacity(8 + user.len() + password.len());
                for part in [user, password] {
                    message.extend(u32::try_from(part.len()).unwrap_or(0).to_be_bytes());
                }
                message.extend(user.as_bytes());
                message.extend(password.as_bytes());
                let sent = stream.write_all(&message).await;
                zeroize::Zeroize::zeroize(&mut message);
                sent?;
            }
        }
        stream.flush().await?;
        if stream.read_u32().await? == 0 {
            return Ok(Verdict::Accepted);
        }
        let reason = if self.minor == 8 { reason(stream).await.unwrap_or_default() } else { String::new() };
        Ok(Verdict::Refused(reason))
    }
}

/// VNC chiffre un défi avec le mot de passe comme clé DES, chaque octet lu à l'envers.
fn response(password: &str, mut challenge: [u8; 16]) -> [u8; 16] {
    let mut key = [0; 8];
    for (slot, byte) in key.iter_mut().zip(password.bytes()) {
        *slot = byte.reverse_bits();
    }
    let cipher = Des::new(&Array::from(key));
    for block in challenge.as_chunks_mut::<8>().0 {
        let mut part = Array::from(*block);
        cipher.encrypt_block(&mut part);
        block.copy_from_slice(&part);
    }
    zeroize::Zeroize::zeroize(&mut key);
    challenge
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_defi_est_chiffre_comme_les_autres_clients() {
        // Valeurs calculées avec OpenSSL : DES-ECB, clé « password » dont chaque octet est inversé.
        let challenge = *b"0123456789abcdef";
        let expected =
            [0x56, 0x45, 0xab, 0xeb, 0x5f, 0x1e, 0x64, 0x75, 0xe8, 0xfe, 0xb1, 0x1b, 0xeb, 0x66, 0xea, 0x19];
        assert_eq!(response("password", challenge), expected);
        // Seuls huit caractères comptent.
        assert_eq!(response("password-plus-long", challenge), expected);
    }

    #[test]
    fn les_versions_sont_ramenees_a_celles_du_standard() {
        for (text, found) in [
            (b"RFB 003.003\n", Some(3)),
            (b"RFB 003.005\n", Some(3)),
            (b"RFB 003.007\n", Some(7)),
            (b"RFB 003.889\n", Some(8)),
            (b"RFB 005.000\n", Some(8)),
            (b"SSH-2.0-Open", None),
        ] {
            assert_eq!(minor(text), found);
        }
    }

    #[test]
    fn un_mot_de_passe_en_clair_demande_un_bastion() {
        assert_eq!(choose(&[256], false), None);
        assert_eq!(choose(&[256], true), Some((256, Need::Account)));
        assert_eq!(choose(&[256, 260, 261], true), Some((261, Need::Password)));
        // TLS sans certificat ne dit pas à qui l'on parle.
        assert_eq!(choose(&[257, 258, 259], false), None);
    }
}
