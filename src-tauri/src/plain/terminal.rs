//! Boucle d'un terminal sans SSH : ce qui est tapé part, ce qui arrive s'affiche.

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Notify;
use tokio::time::timeout;
use tokio_serial::SerialPort;

use super::Line;
use super::telnet::Telnet;
use crate::error::AppError;
use crate::ssh::dialogue::Sink;
use crate::ssh::{Backlog, Display, End, Input, TerminalOptions, charset, encode};

const READ: usize = 16 * 1024;
/// Un équipement qui ne lit plus ne doit pas figer le terminal pour toujours.
const WRITE_LIMIT: Duration = Duration::from_secs(30);
/// Durée habituelle d'un signal Break, comprise par les équipements réseau.
const BREAK: Duration = Duration::from_millis(300);

/// Demandes de signal Break venues de l'interface.
pub type Breaks = Notify;

pub async fn run(
    mut line: Line,
    options: TerminalOptions<'_>,
    mut input: Input,
    breaks: &Breaks,
    backlog: &Backlog,
    sink: &dyn Sink,
) -> Result<End, AppError> {
    let mut telnet = match line {
        Line::Telnet(_) => Some(Telnet::new(*input.size.borrow_and_update())),
        Line::Serial(_) => None,
    };
    let mut display = Display::new(options.encoding, backlog, sink, options.prompts);
    let mut encoder = charset(options.encoding).new_encoder();
    let mut buffer = vec![0; READ];
    if let Some(command) = options.startup_command {
        let typed = encode(&mut encoder, &format!("{command}\r"));
        if !line.send(&telnet.as_ref().map_or(typed.clone(), |telnet| telnet.send(&typed))).await {
            return Ok(End::Lost);
        }
    }
    loop {
        tokio::select! {
            biased;
            keys = input.keys.recv() => {
                let Some(keys) = keys else { return Ok(End::Exited(None)) };
                let typed = encode(&mut encoder, &keys);
                let bytes = telnet.as_ref().map_or_else(|| typed.clone(), |telnet| telnet.send(&typed));
                if !line.send(&bytes).await {
                    return Ok(End::Lost);
                }
                if telnet.as_ref().is_some_and(|telnet| !telnet.echoes()) && !display.show(echo(&typed)).await {
                    return Ok(End::Exited(None));
                }
            }
            () = breaks.notified() => {
                if !line.interrupt().await {
                    return Ok(End::Lost);
                }
            }
            changed = input.size.changed() => {
                if changed.is_err() {
                    return Ok(End::Exited(None));
                }
                let size = *input.size.borrow_and_update();
                let message = telnet.as_mut().map(|telnet| telnet.resize(size)).unwrap_or_default();
                if !line.send(&message).await {
                    return Ok(End::Lost);
                }
            }
            read = line.read(&mut buffer) => {
                let count = match read {
                    // Telnet n'annonce pas la fin : le serveur raccroche.
                    Ok(0) if telnet.is_some() => return Ok(End::Exited(None)),
                    Ok(0) | Err(_) => return Ok(End::Lost),
                    Ok(count) => count,
                };
                let text = match &mut telnet {
                    Some(telnet) => {
                        let (text, reply) = telnet.receive(&buffer[..count]);
                        if !line.send(&reply).await {
                            return Ok(End::Lost);
                        }
                        text
                    }
                    None => buffer[..count].to_vec(),
                };
                if !text.is_empty() && !display.show(text).await {
                    return Ok(End::Exited(None));
                }
            }
            () = display.question() => {}
        }
    }
}

/// Affichage local de la saisie, quand le service ne la renvoie pas.
fn echo(typed: &[u8]) -> Vec<u8> {
    let mut shown = Vec::with_capacity(typed.len() + 2);
    // Une touche de fonction n'a pas de forme lisible.
    if typed.first() == Some(&0x1b) {
        return shown;
    }
    for &byte in typed {
        match byte {
            b'\r' => shown.extend_from_slice(b"\r\n"),
            0x08 | 0x7f => shown.extend_from_slice(b"\x08 \x08"),
            0..0x20 => shown.extend_from_slice(&[b'^', byte + 0x40]),
            _ => shown.push(byte),
        }
    }
    shown
}

impl Line {
    async fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Telnet(stream) => stream.read(buffer).await,
            Self::Serial(port) => port.read(buffer).await,
        }
    }

    /// `false` si la liaison est coupée.
    async fn send(&mut self, bytes: &[u8]) -> bool {
        if bytes.is_empty() {
            return true;
        }
        let work = async {
            match self {
                Self::Telnet(stream) => {
                    stream.write_all(bytes).await?;
                    stream.flush().await
                }
                Self::Serial(port) => port.write_all(bytes).await,
            }
        };
        matches!(timeout(WRITE_LIMIT, work).await, Ok(Ok(())))
    }

    async fn interrupt(&mut self) -> bool {
        match self {
            Self::Telnet(_) => self.send(&Telnet::interrupt()).await,
            Self::Serial(port) => {
                if port.set_break().is_err() {
                    return true;
                }
                tokio::time::sleep(BREAK).await;
                port.clear_break().is_ok()
            }
        }
    }
}
