//! Fichiers et transferts, par le vrai serveur SFTP d'OpenSSH.

use std::os::unix::fs::{PermissionsExt, symlink};

use super::*;
use crate::files::local::Local;
use crate::files::transfers::{Order, Side, TransferStart, TransferState, TransferStatus, Transfers};
use crate::files::{Conflict, FileKind, Remote};

/// Un terminal sans commande, le service SFTP sinon.
pub const SFTP: &str = "Subsystem sftp sftp\n\
    ForceCommand if [ -n \"$SSH_ORIGINAL_COMMAND\" ]; then for s in /usr/libexec/sftp-server \
    /usr/lib/openssh/sftp-server; do [ -x $s ] && exec $s; done; else exec /bin/sh -i; fi";

struct Files {
    server: Server,
    desk: Desk,
    screens: Vec<Screen>,
    remote: Arc<Remote>,
    local: Arc<Local>,
    transfers: Arc<Transfers>,
    told: UnboundedReceiver<TransferState>,
}

impl Files {
    async fn new() -> Option<Self> {
        let server = Server::start(SFTP)?;
        let desk = Desk::new(&server);
        let web = desk.database.save_connection(None, server.draft("web")).unwrap();
        let mut terminal = desk.open("t", &web, None);
        terminal.trust().await;
        terminal.connected().await;
        let purpose = Purpose::Files { connection_id: web.clone(), share: Some("t".into()) };
        let mut files = desk.start("f", desk.database.route(&web).unwrap(), purpose);
        files.connected().await;
        for folder in ["srv", "mac", "private"] {
            fs::create_dir(server.path(folder)).unwrap();
        }
        let remote = desk.sessions.files("f").await.unwrap();
        let local = Arc::new(Local::new(server.path("private")));
        let (sender, told) = unbounded_channel();
        let transfers = Transfers::new(move |state| drop(sender.send(state.clone())));
        Some(Self { server, desk, screens: vec![terminal, files], remote, local, transfers, told })
    }

    fn at(&self, path: &str) -> String {
        self.server.path(path).display().to_string()
    }

    fn write(&self, path: &str, content: impl AsRef<[u8]>) {
        let path = self.server.path(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.server.path(path)).unwrap_or_else(|error| panic!("{path} : {error}"))
    }

    fn mode(&self, path: &str) -> u32 {
        fs::metadata(self.server.path(path)).unwrap().permissions().mode() & 0o777
    }

    fn set_mode(&self, path: &str, mode: u32) {
        fs::set_permissions(self.at(path), PermissionsExt::from_mode(mode)).unwrap();
    }

    /// Noms d'un dossier, provisoires compris.
    fn names(&self, path: &str) -> Vec<String> {
        let items = fs::read_dir(self.server.path(path)).unwrap();
        let mut names: Vec<_> = items.map(|item| item.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    async fn order(
        &self,
        up: bool,
        paths: &[&str],
        folder: &str,
        conflict: Option<Conflict>,
    ) -> AppResult<TransferStart> {
        let (local, remote) = (Side::Local(self.local.clone()), Side::Remote(self.remote.clone()));
        let (source, target) = if up { (local, remote) } else { (remote, local) };
        let paths = paths.iter().map(|path| self.at(path)).collect();
        self.transfers.start(Order { source, paths, target, folder: self.at(folder), conflict }).await
    }

    async fn run(
        &mut self,
        up: bool,
        paths: &[&str],
        folder: &str,
        conflict: Option<Conflict>,
    ) -> TransferState {
        match self.order(up, paths, folder, conflict).await.unwrap() {
            TransferStart::Started { state } => self.finished(&state.id).await,
            TransferStart::Conflicts { existing } => panic!("{existing:?}"),
        }
    }

    async fn finished(&mut self, id: &str) -> TransferState {
        loop {
            let state = timeout(Duration::from_secs(30), self.told.recv()).await.unwrap().unwrap();
            let active = [TransferStatus::Waiting, TransferStatus::Counting, TransferStatus::Running];
            if state.id == id && !active.contains(&state.status) {
                return state;
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn les_fichiers_s_ouvrent_par_la_connexion_du_terminal() {
    let Some(mut files) = Files::new().await else { return };
    // Une seule identification pour le terminal et ses fichiers.
    assert_eq!(files.server.log().matches("Accepted publickey").count(), 1, "{}", files.server.log());
    assert_eq!(files.desk.states(), [SessionState::Active]);
    // Fermer le terminal ne ferme pas l'explorateur.
    files.desk.sessions.close("t");
    files.screens[0].ended().await;
    files.write("srv/a.txt", "a");
    let listing = files.remote.list(Some(&files.at("srv"))).await.unwrap();
    assert_eq!(listing.entries[0].name, "a.txt");
    assert!(files.remote.list(None).await.unwrap().path.starts_with('/'));
    files.desk.sessions.close("f");
    assert_eq!(files.screens[1].ended().await.0, Outcome::Closed);
    assert_eq!(files.desk.sessions.files("f").await.err().unwrap().code, ErrorCode::NotFound);
}

#[tokio::test(flavor = "multi_thread")]
async fn une_coupure_du_reseau_est_annoncee() {
    let Some(server) = Server::start(SFTP) else { return };
    // Relais propre à ce test : l'arrêter coupe le réseau sans toucher à aucun processus.
    let relay = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut draft = server.draft("web");
    draft.port = relay.local_addr().unwrap().port();
    let target = server.port;
    let relay = tokio::spawn(async move {
        let mut open = tokio::task::JoinSet::new();
        while let Ok((mut near, _)) = relay.accept().await {
            open.spawn(async move {
                let mut far = tokio::net::TcpStream::connect(("127.0.0.1", target)).await.unwrap();
                let _ = tokio::io::copy_bidirectional(&mut near, &mut far).await;
            });
        }
    });
    let desk = Desk::new(&server);
    let web = desk.database.save_connection(None, draft).unwrap();
    let route = desk.database.route(&web).unwrap();
    let mut screen = desk.start("f", route, Purpose::Files { connection_id: web, share: None });
    screen.trust().await;
    screen.connected().await;
    assert_eq!(desk.states(), [SessionState::Active]);
    relay.abort();
    let (outcome, _, error, _) = screen.ended().await;
    assert_eq!((outcome, error.unwrap().code), (Outcome::Interrupted, ErrorCode::SshInterrupted));
    assert_eq!(desk.states(), [SessionState::Interrupted]);
}

#[tokio::test(flavor = "multi_thread")]
async fn un_serveur_sans_sftp_le_dit() {
    let Some(server) = Server::start("") else { return };
    let desk = Desk::new(&server);
    let web = desk.database.save_connection(None, server.draft("web")).unwrap();
    let route = desk.database.route(&web).unwrap();
    let mut screen = desk.start("f", route, Purpose::Files { connection_id: web, share: None });
    screen.trust().await;
    let (outcome, _, error, _) = screen.ended().await;
    assert_eq!(outcome, Outcome::Failed);
    assert!(error.unwrap().message.contains("SFTP"));
}

#[tokio::test(flavor = "multi_thread")]
async fn on_parcourt_et_on_range_les_fichiers_du_serveur() {
    let Some(files) = Files::new().await else { return };
    files.write("srv/app/ete.txt", "bonjour");
    symlink(files.at("srv/app"), files.at("srv/vers-app")).unwrap();
    symlink("/nulle/part", files.at("srv/casse")).unwrap();
    let remote = &files.remote;
    let listing = remote.list(Some(&files.at("srv"))).await.unwrap();
    let find = |name: &str| listing.entries.iter().find(|entry| entry.name == name).unwrap();
    assert_eq!((find("app").kind, find("app").link), (FileKind::Folder, false));
    assert_eq!((find("vers-app").kind, find("vers-app").link), (FileKind::Folder, true));
    assert_eq!(find("casse").kind, FileKind::BrokenLink);
    assert_eq!(listing.crumbs.last().unwrap().name, "srv");
    let inside = remote.list(Some(&files.at("srv/app"))).await.unwrap().entries;
    assert_eq!((inside[0].name.as_str(), inside[0].size), ("ete.txt", 7));

    remote.create_folder(&files.at("srv/neuf")).await.unwrap();
    remote.create_file(&files.at("srv/neuf/vide")).await.unwrap();
    let again = remote.create_file(&files.at("srv/neuf/vide")).await;
    assert_eq!(again.unwrap_err().code, ErrorCode::FileConflict);
    remote.set_mode(&files.at("srv/neuf/vide"), 0o640).await.unwrap();
    assert_eq!(files.mode("srv/neuf/vide"), 0o640);
    // Renommer ne remplace jamais.
    let refused = remote.rename(&files.at("srv/neuf/vide"), &files.at("srv/app/ete.txt")).await;
    assert_eq!(refused.unwrap_err().code, ErrorCode::FileConflict);
    remote.rename(&files.at("srv/neuf/vide"), &files.at("srv/app/plein")).await.unwrap();
    assert!(remote.rename(&files.at("srv/app"), &files.at("srv/app/dedans")).await.is_err());

    // Supprimer un lien ne touche pas à sa cible, même à l'intérieur d'un dossier supprimé.
    symlink(files.at("srv/app"), files.at("srv/neuf/lien")).unwrap();
    remote.delete(&files.at("srv/vers-app")).await.unwrap();
    remote.delete(&files.at("srv/neuf")).await.unwrap();
    assert_eq!(files.names("srv/app"), ["ete.txt", "plein"]);
    remote.delete(&files.at("srv/app")).await.unwrap();
    assert_eq!(files.names("srv"), ["casse"]);
    assert!(remote.delete(&files.at("srv/..")).await.is_err());
    assert_eq!(remote.list(Some(&files.at("absent"))).await.unwrap_err().code, ErrorCode::NotFound);
}

#[tokio::test(flavor = "multi_thread")]
async fn un_texte_modifie_garde_ses_droits_et_signale_les_changements() {
    let Some(files) = Files::new().await else { return };
    files.write("srv/conf", "un\r\ndeux\r\n");
    files.set_mode("srv/conf", 0o640);
    symlink(files.at("srv/conf"), files.at("srv/lien")).unwrap();
    let path = files.at("srv/conf");
    let read = files.remote.read_text(&path).await.unwrap();
    assert_eq!((read.text.as_str(), read.crlf), ("un\ndeux\n", true));
    let saved = files.remote.write_text(&path, "un\ntrois\n", true, Some(read.version)).await.unwrap();
    assert_eq!((files.read("srv/conf"), files.mode("srv/conf")), ("un\r\ntrois\r\n".into(), 0o640));

    // Par un lien, la cible est modifiée et le lien reste un lien.
    files.remote.write_text(&files.at("srv/lien"), "par le lien, plus long", false, None).await.unwrap();
    assert!(fs::symlink_metadata(files.at("srv/lien")).unwrap().is_symlink());
    let stale = files.remote.write_text(&path, "autre", false, Some(saved)).await.unwrap_err();
    assert_eq!(stale.code, ErrorCode::FileConflict);
    assert_eq!(files.read("srv/conf"), "par le lien, plus long");

    files.write("srv/binaire", [0u8, 1, 2]);
    assert!(files.remote.read_text(&files.at("srv/binaire")).await.is_err());
    files.write("srv/gros", vec![b'a'; 3 * 1024 * 1024]);
    let big = files.remote.read_text(&files.at("srv/gros")).await.unwrap_err();
    assert!(big.message.contains("trop gros"));
    assert_eq!(files.names("srv"), ["binaire", "conf", "gros", "lien"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn un_dossier_fait_l_aller_retour_sans_changer() {
    let Some(mut files) = Files::new().await else { return };
    let big: Vec<u8> = (0..5_000_000u32).map(|n| (n.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
    files.write("mac/site/gros.bin", &big);
    files.write("mac/site/css/a.css", "a{}");
    files.write("mac/site/.env", "CLE=1");
    fs::create_dir(files.at("mac/site/vide")).unwrap();
    for n in 0..60 {
        files.write(&format!("mac/site/petits/{n}"), n.to_string());
    }
    files.set_mode("mac/site/css/a.css", 0o600);
    symlink("..", files.at("mac/site/boucle")).unwrap();

    let state = files.run(true, &["mac/site"], "srv", None).await;
    assert_eq!(state.status, TransferStatus::Done, "{state:?}");
    assert_eq!((state.files_done, state.files_total, state.skipped), (63, 63, 1));
    assert_eq!((state.bytes_done, state.name.as_str()), (state.bytes_total, "site"));
    assert!(fs::read(files.at("srv/site/gros.bin")).unwrap() == big);
    assert_eq!(files.mode("srv/site/css/a.css"), 0o600);
    assert_eq!(files.names("srv/site"), [".env", "css", "gros.bin", "petits", "vide"]);
    let date = |path: &str| {
        let modified = fs::metadata(files.at(path)).unwrap().modified().unwrap();
        modified.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
    };
    assert_eq!(date("mac/site/.env"), date("srv/site/.env"));

    fs::create_dir(files.at("mac/retour")).unwrap();
    let state = files.run(false, &["srv/site"], "mac/retour", None).await;
    assert_eq!((state.status, state.files_done), (TransferStatus::Done, 63), "{state:?}");
    assert!(fs::read(files.at("mac/retour/site/gros.bin")).unwrap() == big);
    assert_eq!(files.names("mac/retour/site/petits").len(), 60);
}

/// macOS fournit « é » en deux caractères. Le serveur doit recevoir celui que l'on tape.
#[tokio::test(flavor = "multi_thread")]
async fn les_accents_du_mac_arrivent_composes() {
    let Some(mut files) = Files::new().await else { return };
    files.write("mac/re\u{301}sume\u{301}/e\u{301}te\u{301}.txt", "soleil");
    let state = files.run(true, &["mac/re\u{301}sume\u{301}"], "srv", None).await;
    assert_eq!((state.status, state.name.as_str()), (TransferStatus::Done, "r\u{e9}sum\u{e9}"));
    assert_eq!(files.names("srv"), ["r\u{e9}sum\u{e9}"]);
    assert_eq!(files.names("srv/r\u{e9}sum\u{e9}"), ["\u{e9}t\u{e9}.txt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn un_nom_deja_pris_demande_un_choix() {
    let Some(mut files) = Files::new().await else { return };
    files.write("mac/a.txt", "nouveau");
    files.write("mac/dossier/b.txt", "nouveau");
    files.write("mac/dossier/c.txt", "nouveau");
    files.write("srv/a.txt", "ancien");
    files.write("srv/dossier/b.txt", "ancien");
    files.set_mode("srv/a.txt", 0o604);
    let both = ["mac/a.txt", "mac/dossier"];
    let start = files.order(true, &both, "srv", None).await.unwrap();
    let TransferStart::Conflicts { existing } = start else { panic!("{start:?}") };
    let found: Vec<_> = existing.iter().map(|item| (item.name.as_str(), item.folder)).collect();
    assert_eq!(found, [("a.txt", false), ("dossier", true)]);
    assert_eq!(files.read("srv/a.txt"), "ancien");

    let state = files.run(true, &both, "srv", Some(Conflict::Skip)).await;
    assert_eq!((state.status, state.skipped, state.files_done), (TransferStatus::Done, 2, 1));
    assert_eq!(files.read("srv/dossier/b.txt"), "ancien");
    assert_eq!(files.read("srv/dossier/c.txt"), "nouveau");

    files.run(true, &both, "srv", Some(Conflict::Rename)).await;
    assert_eq!(files.names("srv"), ["a 2.txt", "a.txt", "dossier", "dossier 2"]);

    files.run(true, &both, "srv", Some(Conflict::Replace)).await;
    assert_eq!((files.read("srv/a.txt"), files.mode("srv/a.txt")), ("nouveau".into(), 0o604));
    assert_eq!(files.read("srv/dossier/b.txt"), "nouveau");
}

#[tokio::test(flavor = "multi_thread")]
async fn un_echec_n_arrete_pas_le_reste_et_se_reprend() {
    let Some(mut files) = Files::new().await else { return };
    files.write("srv/lot/a", "a");
    files.write("srv/lot/secret", "s");
    files.write("srv/lot/z", "z");
    files.set_mode("srv/lot/secret", 0);
    if fs::read(files.at("srv/lot/secret")).is_ok() {
        return; // Compte administrateur : aucun fichier ne lui est refusé.
    }
    let state = files.run(false, &["srv/lot"], "mac", None).await;
    assert_eq!((state.status, state.files_done, state.failed), (TransferStatus::Failed, 2, 1), "{state:?}");
    assert_eq!(state.failures, ["secret"]);
    assert_eq!(state.error.unwrap().code, ErrorCode::FileDenied);
    assert_eq!(files.names("mac/lot"), ["a", "z"]);

    // Ce qui est arrivé n'est pas recopié : une modification faite depuis est conservée.
    files.write("mac/lot/a", "modifié depuis");
    files.set_mode("srv/lot/secret", 0o600);
    let (local, remote) = (Side::Local(files.local.clone()), Side::Remote(files.remote.clone()));
    files.transfers.retry(&state.id, remote, local).unwrap();
    let state = files.finished(&state.id).await;
    assert_eq!((state.status, state.files_done, state.failed), (TransferStatus::Done, 3, 0), "{state:?}");
    assert_eq!(files.read("mac/lot/secret"), "s");
    assert_eq!(files.read("mac/lot/a"), "modifié depuis");
    files.transfers.forget(std::slice::from_ref(&state.id));
    assert!(files.transfers.cancel(&state.id).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn une_annulation_ne_laisse_rien_d_incomplet() {
    let Some(mut files) = Files::new().await else { return };
    files.write("srv/x", "déjà là");
    // Fichier creux : sa taille n'occupe pas le disque, et l'annulation arrive bien avant la fin.
    fs::File::create(files.at("mac/x")).unwrap().set_len(2_000_000_000).unwrap();
    let started = files.order(true, &["mac/x"], "srv", Some(Conflict::Replace)).await.unwrap();
    let TransferStart::Started { state } = started else { panic!() };
    while files.told.recv().await.unwrap().bytes_done == 0 {}
    assert_eq!(files.transfers.active_count(), 1);
    files.transfers.cancel(&state.id).unwrap();
    let state = files.finished(&state.id).await;
    assert_eq!((state.status, files.transfers.active_count()), (TransferStatus::Cancelled, 0));
    assert_eq!((files.names("srv"), files.read("srv/x")), (vec!["x".to_owned()], "déjà là".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn les_donnees_de_vortex_et_les_boucles_sont_refusees() {
    let Some(mut files) = Files::new().await else { return };
    files.write("private/vortex.db", "coffre");
    symlink(files.at("private"), files.at("mac/detour")).unwrap();
    files.write("srv/a/b", "b");
    for path in ["private/vortex.db", "mac/detour/vortex.db"] {
        let refused = files.order(true, &[path], "srv", None).await.unwrap_err();
        assert_eq!(refused.code, ErrorCode::FileDenied);
    }
    assert!(files.order(false, &["srv/a"], "mac/detour", None).await.is_err());
    assert!(files.local.list(&files.at("mac/detour")).is_err());
    assert!(files.local.list(&files.at("mac/../private")).is_err());

    // D'un serveur vers lui-même : jamais sur soi, ni dans soi.
    let order = |folder: &str, conflict| Order {
        source: Side::Remote(files.remote.clone()),
        paths: vec![files.at("srv/a")],
        target: Side::Remote(files.remote.clone()),
        folder: files.at(folder),
        conflict,
    };
    assert!(files.transfers.start(order("srv", Some(Conflict::Replace))).await.is_err());
    assert!(files.transfers.start(order("srv/a", None)).await.is_err());
    let copy = files.transfers.start(order("srv", Some(Conflict::Rename))).await.unwrap();
    let TransferStart::Started { state } = copy else { panic!() };
    files.finished(&state.id).await;
    assert_eq!((files.read("srv/a/b"), files.read("srv/a 2/b")), ("b".into(), "b".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn on_copie_d_un_serveur_a_l_autre() {
    let (Some(mut one), Some(two)) = (Files::new().await, Files::new().await) else { return };
    one.write("srv/app/conf", "partagé");
    let order = Order {
        source: Side::Remote(one.remote.clone()),
        paths: vec![one.at("srv/app")],
        target: Side::Remote(two.remote.clone()),
        folder: two.at("srv"),
        conflict: None,
    };
    let TransferStart::Started { state } = one.transfers.start(order).await.unwrap() else { panic!() };
    assert_eq!(one.finished(&state.id).await.status, TransferStatus::Done);
    assert_eq!(two.read("srv/app/conf"), "partagé");
}
