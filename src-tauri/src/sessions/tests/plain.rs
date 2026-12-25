//! Telnet et port série, contre un vrai service et une vraie ligne de cette machine.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

use serialport::{SerialPort, TTYPort};

use super::*;
use crate::storage::{Protocol, SettingsPatch};

const IAC: u8 = 255;

/// Service qui négocie comme `telnetd`, demande un nom puis un mot de passe, et répète les lignes.
fn telnetd() -> (u16, std::thread::JoinHandle<Vec<u8>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let work = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut received = Vec::new();
        stream.write_all(&[IAC, 253, 24, IAC, 253, 31, IAC, 253, 39, IAC, 251, 1, IAC, 251, 3]).unwrap();
        stream.write_all(b"login: ").unwrap();
        read_until(&mut stream, &mut received, b"admin\r\0");
        stream.write_all(b"admin\r\nPassword: ").unwrap();
        read_until(&mut stream, &mut received, b"\r\0");
        stream.write_all(b"\r\nBienvenue\r\n$ ").unwrap();
        read_until(&mut stream, &mut received, b"exit\r\0");
        received
    });
    (port, work)
}

fn read_until(stream: &mut TcpStream, received: &mut Vec<u8>, end: &[u8]) {
    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let from = received.len();
    let mut buffer = [0; 1024];
    while !received[from..].windows(end.len()).any(|part| part == end) {
        let count = stream.read(&mut buffer).unwrap();
        assert!(count > 0, "la connexion s'est fermée");
        received.extend_from_slice(&buffer[..count]);
    }
}

fn telnet(port: u16) -> ConnectionDraft {
    let mut draft = crate::storage::sample("commutateur", "127.0.0.1");
    (draft.protocol, draft.port) = (Protocol::Telnet, port);
    draft
}

fn allow(desk: &Desk) {
    desk.database
        .update_settings(&SettingsPatch { telnet_enabled: Some(true), ..Default::default() })
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn telnet_reste_coupe_tant_qu_il_n_est_pas_autorise() {
    let home = tempfile::tempdir().unwrap();
    let desk = Desk::at(home.path().into());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let id = desk.database.save_connection(None, telnet(port)).unwrap();
    let (outcome, _, error, _) = desk.open("t", &id, None).ended().await;
    assert_eq!(outcome, Outcome::Failed);
    assert!(error.unwrap().message.contains("désactivé"));
    assert!(listener.accept().is_err(), "rien ne doit partir");
}

#[tokio::test(flavor = "multi_thread")]
async fn une_session_telnet_negocie_et_propose_le_coffre() {
    let home = tempfile::tempdir().unwrap();
    let desk = Desk::at(home.path().into());
    allow(&desk);
    let (port, server) = telnetd();
    let id = desk.database.save_connection(None, telnet(port)).unwrap();
    let mut screen = desk.open("t", &id, None);
    let info = screen.connected().await;
    assert!(!info.encrypted && info.fingerprint.is_none());
    screen.until("login: ").await;
    assert_eq!(desk.sessions.open_count(), 1);
    screen.type_line("admin");
    let prompt = screen.password_prompt().await.unwrap();
    assert!(!prompt.sudo);
    desk.sessions.answer_prompt("t", prompt.id, &Secret::new("s3cret")).unwrap();
    while !screen.text.contains("Bienvenue") {
        screen.next().await;
    }
    assert!(!screen.text.contains("s3cret"));
    desk.sessions.resize("t", Size { columns: 132, rows: 50 }).unwrap();
    // La réponse aux dimensions part avant la suite.
    tokio::time::sleep(Duration::from_millis(100)).await;
    screen.type_line("exit");
    let (outcome, ..) = screen.ended().await;
    assert_eq!(outcome, Outcome::Closed);
    assert_eq!(desk.states(), [SessionState::Closed]);
    let received = server.join().unwrap();
    let has = |part: &[u8]| received.windows(part.len()).any(|found| found == part);
    assert!(has(&[IAC, 250, 31, 0, 80, 0, 24, IAC, 240]) && has(&[IAC, 250, 31, 0, 132, 0, 50, IAC, 240]));
    assert!(has(&[IAC, 252, 39]), "l'environnement n'est pas donné");
    assert!(has(b"s3cret\r\0"));
}

#[tokio::test(flavor = "multi_thread")]
async fn telnet_traverse_un_bastion_ssh() {
    let Some(bastion) = Server::start("") else { return };
    let desk = Desk::new(&bastion);
    allow(&desk);
    let (port, server) = telnetd();
    let mut target = telnet(port);
    target.jump_connection_id = Some(desk.database.save_connection(None, bastion.draft("bastion")).unwrap());
    let id = desk.database.save_connection(None, target.clone()).unwrap();
    let mut screen = desk.open("t", &id, None);
    screen.trust().await;
    let info = screen.connected().await;
    assert_eq!(info.via, ["bastion"]);
    screen.until("login: ").await;
    for line in ["admin", "x", "exit"] {
        screen.type_line(line);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    server.join().unwrap();

    // Une connexion Telnet ne peut pas servir de bastion.
    target.jump_connection_id = Some(id);
    assert!(desk.database.save_connection(None, target).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn une_ligne_serie_echange_dans_les_deux_sens() {
    let home = tempfile::tempdir().unwrap();
    let desk = Desk::at(home.path().into());
    let (mut device, line) = TTYPort::pair().unwrap();
    let name = line.name().unwrap();
    let mut draft = crate::storage::sample("console", &name);
    draft.protocol = Protocol::Serial;
    let id = desk.database.save_connection(None, draft).unwrap();
    // Sinon, le port resterait réservé par ce test.
    drop(line);
    let mut screen = desk.open("s", &id, None);
    if let SessionEvent::Ended { error, .. } = screen.event().await {
        panic!("{error:?}");
    }
    device.write_all(b"Switch> ").unwrap();
    screen.until("Switch> ").await;
    screen.type_line("show version");
    device.set_timeout(Duration::from_secs(5)).unwrap();
    let mut received = [0; 13];
    device.read_exact(&mut received).unwrap();
    assert_eq!(&received, b"show version\r");
    desk.sessions.close("s");
    assert_eq!(screen.ended().await.0, Outcome::Closed);
}

#[tokio::test(flavor = "multi_thread")]
async fn un_port_serie_absent_est_explique() {
    let home = tempfile::tempdir().unwrap();
    let desk = Desk::at(home.path().into());
    let mut draft = crate::storage::sample("console", "/dev/cu.absent");
    draft.protocol = Protocol::Serial;
    let id = desk.database.save_connection(None, draft).unwrap();
    let (outcome, _, error, _) = desk.open("s", &id, None).ended().await;
    assert_eq!(outcome, Outcome::Failed);
    assert!(error.unwrap().message.contains("introuvable"));
}

/// À lancer à la main contre un `telnetd` : `VORTEX_TELNET_PORT=… cargo test vrai_telnetd -- --ignored`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "demande un serveur Telnet"]
async fn un_vrai_telnetd_ouvre_une_session() {
    let port = std::env::var("VORTEX_TELNET_PORT").unwrap().parse().unwrap();
    let home = tempfile::tempdir().unwrap();
    let desk = Desk::at(home.path().into());
    allow(&desk);
    let id = desk.database.save_connection(None, telnet(port)).unwrap();
    let mut screen = desk.open("t", &id, None);
    screen.connected().await;
    while !screen.text.contains("login: ") {
        screen.next().await;
    }
    screen.type_line("admin");
    let prompt = screen.password_prompt().await.unwrap();
    desk.sessions.answer_prompt("t", prompt.id, &Secret::new("essai-vortex")).unwrap();
    while !screen.text.contains("$ ") {
        screen.next().await;
    }
    assert!(!screen.text.contains("essai-vortex"));
    desk.sessions.resize("t", Size { columns: 101, rows: 33 }).unwrap();
    screen.text.clear();
    screen.type_line("stty size; echo $TERM; exit");
    while !screen.text.contains("33 101") || !screen.text.contains("xterm-256color") {
        screen.next().await;
    }
    while screen.next().await.is_none() {}
}
