//! Ping et traceroute, par les programmes du système : eux seuls ont le droit d'envoyer de l'ICMP.
//! L'hôte est d'abord résolu ici. Le programme ne reçoit donc qu'une adresse IP, jamais une saisie,
//! et il est lancé sans shell, par son chemin complet.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::Command;
use ts_rs::TS;

use super::{failed, resolve};
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum RouteProbe {
    Ping { count: u8 },
    Traceroute,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct RouteReport {
    pub address: String,
    /// Le programme a reçu au moins une réponse.
    pub answered: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Os {
    Mac,
    Linux,
    Windows,
}

const OS: Os = if cfg!(target_os = "macos") {
    Os::Mac
} else if cfg!(target_os = "windows") {
    Os::Windows
} else {
    Os::Linux
};

/// Programmes possibles, par ordre de préférence, et leurs options.
fn programs(os: Os, probe: RouteProbe, v6: bool) -> Vec<(&'static str, Vec<String>)> {
    let args = |list: &[&str]| list.iter().map(|item| (*item).to_owned()).collect::<Vec<_>>();
    match probe {
        RouteProbe::Ping { count } => {
            let count = count.to_string();
            match os {
                Os::Mac => vec![(if v6 { "ping6" } else { "ping" }, args(&["-c", &count]))],
                Os::Linux => vec![("ping", args(&["-n", "-c", &count, "-W", "2"]))],
                Os::Windows => vec![("ping.exe", args(&["-n", &count]))],
            }
        }
        RouteProbe::Traceroute => match os {
            Os::Mac => {
                let program = if v6 { "traceroute6" } else { "traceroute" };
                vec![(program, args(&["-m", "30", "-q", "1", "-w", "2"]))]
            }
            Os::Linux => vec![
                ("traceroute", args(&["-m", "30", "-q", "1", "-w", "2"])),
                ("tracepath", args(&["-m", "30"])),
            ],
            Os::Windows => vec![("tracert.exe", args(&["-h", "30", "-w", "2000"]))],
        },
    }
}

/// Dossiers du système seulement : `PATH` peut contenir n'importe quoi.
fn folders() -> Vec<PathBuf> {
    if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        return vec![Path::new(&root).join("System32")];
    }
    ["/sbin", "/usr/sbin", "/bin", "/usr/bin"].map(PathBuf::from).to_vec()
}

fn address_text(address: &SocketAddr) -> String {
    match address {
        // L'interface d'une adresse de lien local fait partie de l'adresse.
        SocketAddr::V6(v6) if v6.scope_id() != 0 => format!("{}%{}", v6.ip(), v6.scope_id()),
        address => address.ip().to_string(),
    }
}

/// Les programmes de Windows écrivent dans la page de code de la console, 850 en Europe de l'Ouest.
fn decode(bytes: &[u8]) -> String {
    const CP850: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜø£Ø×ƒáíóúñÑªº¿®¬½¼¡«»░▒▓│┤ÁÂÀ©╣║╗╝¢¥┐└┴┬├─┼ãÃ╚╔╩╦╠═╬¤ðÐÊËÈıÍÎÏ┘┌█▄¦Ì▀ÓßÔÒõÕµþÞÚÛÙýÝ¯´\u{ad}±‗¾¶§÷¸°¨·¹³²■\u{a0}";
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes
            .iter()
            .map(|byte| match byte {
                0..128 => char::from(*byte),
                _ => CP850.chars().nth(usize::from(byte - 128)).unwrap_or('?'),
            })
            .collect(),
    }
}

async fn follow(source: impl AsyncRead + Unpin, line: &(impl Fn(String) + Sync)) {
    let mut reader = BufReader::new(source);
    let mut bytes = Vec::new();
    while matches!(reader.read_until(b'\n', &mut bytes).await, Ok(count) if count > 0) {
        let text = decode(&bytes);
        let text = text.trim_end();
        if !text.is_empty() {
            line(text.to_owned());
        }
        bytes.clear();
    }
}

/// Chaque ligne du programme passe par `line` dès qu'elle est écrite.
pub async fn run(host: &str, probe: RouteProbe, line: impl Fn(String) + Sync) -> AppResult<RouteReport> {
    if let RouteProbe::Ping { count } = probe
        && !(1..=100).contains(&count)
    {
        return Err(AppError::invalid("Un ping envoie entre 1 et 100 paquets."));
    }
    let address = resolve(host, 0).await?[0];
    let candidates = programs(OS, probe, address.is_ipv6());
    let name = candidates[0].0;
    let found = candidates.into_iter().find_map(|(program, args)| {
        let path = folders().into_iter().map(|folder| folder.join(program)).find(|path| path.is_file())?;
        Some((path, args))
    });
    let (program, args) = found.ok_or_else(|| {
        failed(format!("Le programme « {name} » n'est pas installé sur cet ordinateur."))
            .action("Installez-le avec le gestionnaire de paquets de votre système.")
    })?;
    let address = address_text(&address);
    let mut command = Command::new(program);
    command
        .args(args)
        .arg(&address)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = command
        .spawn()
        .map_err(|error| failed("Ce programme n'a pas pu démarrer.").detail(error.kind().to_string()))?;
    let output = async {
        if let Some(stdout) = child.stdout.take() {
            follow(stdout, &line).await;
        }
    };
    let errors = async {
        if let Some(stderr) = child.stderr.take() {
            follow(stderr, &line).await;
        }
    };
    tokio::join!(output, errors);
    let status = child
        .wait()
        .await
        .map_err(|error| failed("Ce programme a été interrompu.").detail(error.kind().to_string()))?;
    Ok(RouteReport { address, answered: status.success() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn chaque_systeme_recoit_ses_propres_options() {
        let ping = RouteProbe::Ping { count: 4 };
        assert_eq!(programs(Os::Windows, ping, false)[0], ("ping.exe", vec!["-n".into(), "4".into()]));
        assert_eq!(programs(Os::Mac, ping, true)[0].0, "ping6");
        assert_eq!(programs(Os::Linux, RouteProbe::Traceroute, false).len(), 2);
        assert_eq!(programs(Os::Windows, RouteProbe::Traceroute, true)[0].0, "tracert.exe");
    }

    #[test]
    fn la_sortie_de_windows_garde_ses_accents() {
        assert_eq!(decode(b"D\x82lai d'attente d\x82pass\x82"), "Délai d'attente dépassé");
        assert_eq!(decode("déjà".as_bytes()), "déjà");
        assert_eq!(decode(&[255]), "\u{a0}");
    }

    #[test]
    fn une_adresse_de_lien_local_garde_son_interface() {
        let address = std::net::SocketAddrV6::new("fe80::1".parse().unwrap(), 0, 0, 4).into();
        assert_eq!(address_text(&address), "fe80::1%4");
    }

    #[tokio::test]
    async fn cette_machine_repond_a_un_ping() {
        if !folders().iter().any(|folder| folder.join("ping").is_file()) {
            eprintln!("ping absent : test sans effet");
            return;
        }
        let lines = Mutex::new(Vec::new());
        let report = run("127.0.0.1", RouteProbe::Ping { count: 1 }, |line| lines.lock().unwrap().push(line));
        let report = report.await.unwrap();
        let lines = lines.lock().unwrap();
        assert!(report.answered, "{lines:?}");
        assert!(lines.iter().any(|line| line.contains("127.0.0.1")), "{lines:?}");
    }

    #[tokio::test]
    async fn un_nombre_de_paquets_excessif_est_refuse() {
        assert!(run("127.0.0.1", RouteProbe::Ping { count: 0 }, |_| {}).await.is_err());
        assert!(run("127.0.0.1", RouteProbe::Ping { count: 200 }, |_| {}).await.is_err());
    }
}
