//! Supervision et installation d'une clé, face à un vrai serveur OpenSSH.

use super::*;

/// Une commande demandée est exécutée, comme sur un serveur ordinaire. Sinon, un terminal.
const COMMANDS: &str = "Subsystem sftp internal-sftp\n\
    ForceCommand if [ -n \"$SSH_ORIGINAL_COMMAND\" ]; then exec /bin/sh -c \"$SSH_ORIGINAL_COMMAND\"; \
    else exec /bin/sh -i; fi";

#[tokio::test]
async fn un_serveur_se_mesure_a_la_demande() {
    let Some(server) = Server::start(COMMANDS) else { return };
    let desk = Desk::new(&server);
    let web = desk.database.save_connection(None, server.draft("web")).unwrap();
    let mut terminal = desk.open("t", &web, None);
    terminal.trust().await;
    terminal.connected().await;

    let first = desk.sessions.measure("t").await.unwrap();
    assert!(first.first);
    let memory = first.memory.unwrap();
    assert!(memory.used > 0 && memory.used <= memory.total, "{memory:?}");
    assert!(first.uptime.unwrap() > 0 && first.load.is_some() && first.cores.unwrap() > 0);
    assert!(first.disks.unwrap().iter().any(|disk| disk.mount == "/"));

    tokio::time::sleep(Duration::from_millis(300)).await;
    let second = desk.sessions.measure("t").await.unwrap();
    assert!(!second.first);
    assert!((0.0..=100.0).contains(&second.cpu.unwrap()), "{second:?}");

    // Le terminal, lui, n'a rien vu passer.
    desk.sessions.write("t", "echo intact\r".into()).unwrap();
    terminal.until("intact").await;
    desk.sessions.close("t");
    terminal.ended().await;
    assert_eq!(desk.sessions.measure("t").await.unwrap_err().code, ErrorCode::NotFound);
}

/// Le vrai dossier personnel n'est jamais touché : l'essai se fait dans un dossier à part.
#[tokio::test]
async fn une_cle_s_installe_avec_les_droits_attendus() {
    use std::os::unix::fs::PermissionsExt;
    let Some(server) = Server::start(super::files::SFTP) else { return };
    let desk = Desk::new(&server);
    let web = desk.database.save_connection(None, server.draft("web")).unwrap();
    let mut terminal = desk.open("t", &web, None);
    terminal.trust().await;
    terminal.connected().await;

    let remote = desk.sessions.files("t").await.unwrap();
    let home = server.path("maison");
    fs::create_dir(&home).unwrap();
    let home = home.display().to_string();
    let key = fs::read_to_string(server.path("user.pub")).unwrap();
    assert!(remote.authorize_in(&home, key.trim()).await.unwrap());
    assert!(!remote.authorize_in(&home, key.trim()).await.unwrap());
    let other = fs::read_to_string(server.path("locked.pub")).unwrap();
    assert!(remote.authorize_in(&home, other.trim()).await.unwrap());

    let mode = |path: &str| fs::metadata(server.path(path)).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode("maison/.ssh"), mode("maison/.ssh/authorized_keys")), (0o700, 0o600));
    let written = fs::read_to_string(server.path("maison/.ssh/authorized_keys")).unwrap();
    assert_eq!(written, format!("{}\n{}\n", key.trim(), other.trim()));
}
