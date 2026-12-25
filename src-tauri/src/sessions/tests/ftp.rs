//! Fichiers par FTP. Un petit serveur, écrit ici, joue les cas difficiles ; `scripts/test-ftp.sh` essaie
//! trois vrais serveurs.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};

use super::*;
use crate::files::local::Local;
use crate::files::transfers::{Order, Side, TransferStart, TransferState, TransferStatus, Transfers};
use crate::files::{Conflict, FileKind, Remote};
use crate::storage::Protocol;

const PASSWORD: &str = "essai-vortex";

fn draft(protocol: Protocol, port: u16) -> ConnectionDraft {
    let mut draft = crate::storage::sample("fichiers", "127.0.0.1");
    (draft.protocol, draft.port, draft.username) = (protocol, port, Some("vortex".into()));
    draft
}

#[derive(Default)]
struct Shop {
    files: HashMap<String, Vec<u8>>,
    /// Le serveur coupe les données de ce fichier avant la fin, puis avoue l'échec.
    cut: Option<String>,
    /// Nombre de connexions acceptées en même temps.
    most: usize,
    open: usize,
    peak: usize,
    commands: Vec<String>,
}

/// Serveur FTP réduit à un dossier, sans MLSD ni sous-dossier.
fn serve(shop: Shop) -> (u16, Arc<Mutex<Shop>>) {
    let shop = Arc::new(Mutex::new(shop));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let served = shop.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let (stream, shop) = (stream.unwrap(), served.clone());
            std::thread::spawn(move || {
                let _ = talk(stream, &shop);
            });
        }
    });
    (port, shop)
}

fn talk(mut control: TcpStream, shop: &Mutex<Shop>) -> std::io::Result<()> {
    struct Leaving<'a>(&'a Mutex<Shop>);
    impl Drop for Leaving<'_> {
        fn drop(&mut self) {
            self.0.lock().unwrap().open -= 1;
        }
    }
    let full = {
        let mut shop = shop.lock().unwrap();
        shop.open += 1;
        shop.peak = shop.peak.max(shop.open.min(shop.most));
        shop.open > shop.most
    };
    let _leaving = Leaving(shop);
    if full {
        return control.write_all(b"421 Trop de connexions.\r\n");
    }
    control.write_all(b"220 essai\r\n")?;
    let mut lines = BufReader::new(control.try_clone()?).lines();
    let mut passive: Option<TcpListener> = None;
    let mut from = String::new();
    while let Some(Ok(line)) = lines.next() {
        shop.lock().unwrap().commands.push(line.clone());
        let (verb, argument) = line.split_once(' ').unwrap_or((&line, ""));
        let reply = match verb {
            "USER" => "331 mot de passe",
            "PASS" if argument == PASSWORD => "230 ok",
            "PASS" => "530 non",
            "TYPE" | "NOOP" => "200 ok",
            "PWD" => "257 \"/\"",
            "CWD" if argument == "/" => "250 ok",
            "SIZE" => {
                let size = shop.lock().unwrap().files.get(argument).map(Vec::len);
                let reply = size.map_or("550 absent".into(), |size| format!("213 {size}"));
                control.write_all(format!("{reply}\r\n").as_bytes())?;
                continue;
            }
            "PASV" => {
                let listener = TcpListener::bind("127.0.0.1:0")?;
                let port = listener.local_addr()?.port();
                passive = Some(listener);
                // Une autre machine : le client ne doit pas suivre cette adresse.
                let reply = format!("227 ok (192,0,2,66,{},{})\r\n", port / 256, port % 256);
                control.write_all(reply.as_bytes())?;
                continue;
            }
            "LIST" | "RETR" | "STOR" => {
                let known = verb != "RETR" || shop.lock().unwrap().files.contains_key(argument);
                let Some(listener) = passive.take().filter(|_| known) else {
                    control.write_all(b"550 absent\r\n")?;
                    continue;
                };
                control.write_all(b"150 ok\r\n")?;
                let (mut data, _) = listener.accept()?;
                let mut end = "226 ok";
                if verb == "STOR" {
                    let mut content = Vec::new();
                    data.read_to_end(&mut content)?;
                    shop.lock().unwrap().files.insert(argument.into(), content);
                } else {
                    let mut content = Vec::new();
                    let shop = shop.lock().unwrap();
                    if verb == "RETR" {
                        content = shop.files[argument].clone();
                        if shop.cut.as_deref() == Some(argument) {
                            content.truncate(content.len() / 2);
                            end = "426 coupé";
                        }
                    } else {
                        for (name, file) in &shop.files {
                            let name = name.trim_start_matches('/');
                            writeln!(content, "-rw-r--r-- 1 a b {} Jan 02 2025 {name}\r", file.len())?;
                        }
                    }
                    drop(shop);
                    data.write_all(&content)?;
                }
                let _ = data.shutdown(Shutdown::Both);
                end
            }
            "DELE" if shop.lock().unwrap().files.remove(argument).is_some() => "250 ok",
            "RNFR" => {
                from = argument.into();
                "350 ok"
            }
            // Comme IIS : un nom déjà pris n'est pas remplacé.
            "RNTO" if shop.lock().unwrap().files.contains_key(argument) => "550 pris",
            "RNTO" => {
                let mut shop = shop.lock().unwrap();
                let content = shop.files.remove(&from).unwrap();
                shop.files.insert(argument.into(), content);
                "250 ok"
            }
            _ => "502 inconnu",
        };
        control.write_all(format!("{reply}\r\n").as_bytes())?;
    }
    Ok(())
}

struct Bench {
    desk: Desk,
    screen: Screen,
    remote: Arc<Remote>,
    local: Arc<Local>,
    transfers: Arc<Transfers>,
    told: UnboundedReceiver<TransferState>,
    home: tempfile::TempDir,
}

impl Bench {
    async fn new(protocol: Protocol, port: u16) -> Self {
        let home = tempfile::tempdir().unwrap();
        let desk = Desk::at(home.path().into());
        let id = desk.database.save_connection(None, draft(protocol, port)).unwrap();
        let purpose = Purpose::Files { connection_id: id.clone(), share: None };
        let mut screen = desk.start("f", desk.database.route(&id).unwrap(), purpose);
        if protocol == Protocol::Ftps {
            let (id, question) = screen.question().await;
            let Question::Certificate { changed: false, certificate, .. } = question else {
                panic!("{question:?}")
            };
            assert_eq!(certificate.subject, "CN=essai");
            screen.answer(id, Answer::Trust);
        }
        let (id, question) = screen.question().await;
        assert!(matches!(question, Question::Password { refused: false, .. }), "{question:?}");
        screen.answer(id, typed(Secret::new("faux")));
        let (id, question) = screen.question().await;
        assert!(matches!(question, Question::Password { refused: true, .. }), "{question:?}");
        screen.answer(id, typed(Secret::new(PASSWORD)));
        assert_eq!(screen.connected().await.encrypted, protocol == Protocol::Ftps);
        let remote = desk.sessions.files("f").await.unwrap();
        let local = Arc::new(Local::new(home.path().join("private")));
        let (sender, told) = unbounded_channel();
        let transfers = Transfers::new(move |state| drop(sender.send(state.clone())));
        Self { desk, screen, remote, local, transfers, told, home }
    }

    fn path(&self, name: &str) -> String {
        self.home.path().join(name).display().to_string()
    }

    async fn copy(&mut self, order: Order) -> TransferState {
        let TransferStart::Started { state } = self.transfers.start(order).await.unwrap() else {
            panic!("un nom est déjà pris")
        };
        loop {
            let told = timeout(Duration::from_secs(60), self.told.recv()).await.unwrap().unwrap();
            let active = [TransferStatus::Waiting, TransferStatus::Counting, TransferStatus::Running];
            if told.id == state.id && !active.contains(&told.status) {
                return told;
            }
        }
    }

    async fn send(&mut self, name: &str, folder: &str, conflict: Option<Conflict>) -> TransferState {
        let (source, target) = (Side::Local(self.local.clone()), Side::Remote(self.remote.clone()));
        let paths = vec![self.path(name)];
        self.copy(Order { source, paths, target, folder: folder.into(), conflict }).await
    }

    async fn fetch(&mut self, path: &str, folder: &str) -> TransferState {
        let (source, target) = (Side::Remote(self.remote.clone()), Side::Local(self.local.clone()));
        let folder = self.path(folder);
        fs::create_dir_all(&folder).unwrap();
        self.copy(Order { source, paths: vec![path.into()], target, folder, conflict: None }).await
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn un_telechargement_ftp_coupe_n_est_pas_pris_pour_un_fichier_complet() {
    let files = [("/a.txt", "entier"), ("/b.txt", "coupé en route")];
    let files = files.map(|(name, text)| (name.to_owned(), text.as_bytes().to_vec())).into();
    let (port, shop) = serve(Shop { files, cut: Some("/b.txt".into()), most: 9, ..Shop::default() });
    let mut bench = Bench::new(Protocol::Ftp, port).await;
    assert_eq!(bench.remote.list(None).await.unwrap().entries.len(), 2);
    assert_eq!(bench.fetch("/a.txt", "recu").await.status, TransferStatus::Done);
    let failed = bench.fetch("/b.txt", "recu").await;
    assert_eq!((failed.status, failed.failed), (TransferStatus::Failed, 1));
    let names: Vec<_> =
        fs::read_dir(bench.path("recu")).unwrap().map(|item| item.unwrap().file_name()).collect();
    assert_eq!(names, ["a.txt"]);
    assert!(!shop.lock().unwrap().commands.iter().any(|line| line.starts_with("PORT")));
    bench.desk.sessions.close("f");
    assert_eq!(bench.screen.ended().await.0, Outcome::Closed);
}

#[tokio::test(flavor = "multi_thread")]
async fn un_serveur_ftp_avare_en_connexions_suffit() {
    let (port, shop) = serve(Shop { most: 2, ..Shop::default() });
    let mut bench = Bench::new(Protocol::Ftp, port).await;
    fs::create_dir(bench.path("lot")).unwrap();
    for name in ["un", "deux", "trois"] {
        fs::write(bench.path(name), name).unwrap();
        assert_eq!(bench.send(name, "/", None).await.status, TransferStatus::Done);
    }
    // Les trois en même temps, alors qu'une seule connexion reste pour les transferts.
    let (source, target) = (Side::Remote(bench.remote.clone()), Side::Local(bench.local.clone()));
    let paths = ["/un", "/deux", "/trois"].map(str::to_owned).to_vec();
    let order = Order { source, paths, target, folder: bench.path("lot"), conflict: None };
    let state = bench.copy(order).await;
    assert_eq!((state.status, state.files_done), (TransferStatus::Done, 3), "{:?}", state.error);
    assert_eq!(shop.lock().unwrap().peak, 2);
    // Un serveur qui ne remplace pas d'un coup : l'ancien contenu est mis de côté, puis retiré.
    fs::write(bench.path("un"), "neuf").unwrap();
    assert_eq!(bench.send("un", "/", Some(Conflict::Replace)).await.status, TransferStatus::Done);
    let shop = shop.lock().unwrap();
    assert_eq!((shop.files.len(), &shop.files["/un"][..]), (3, &b"neuf"[..]));
}

#[tokio::test(flavor = "multi_thread")]
async fn ftps_ne_se_rabat_jamais_sur_une_connexion_en_clair() {
    let (port, shop) = serve(Shop { most: 9, ..Shop::default() });
    let home = tempfile::tempdir().unwrap();
    let desk = Desk::at(home.path().into());
    let id = desk.database.save_connection(None, draft(Protocol::Ftps, port)).unwrap();
    let purpose = Purpose::Files { connection_id: id.clone(), share: None };
    let mut screen = desk.start("f", desk.database.route(&id).unwrap(), purpose);
    let (outcome, _, error, _) = screen.ended().await;
    assert_eq!(outcome, Outcome::Failed);
    assert!(error.unwrap().message.contains("ne propose pas FTPS"));
    assert_eq!(shop.lock().unwrap().commands, ["AUTH TLS"]);
}

fn in_box(command: &str) -> String {
    let name = std::env::var("VORTEX_TEST_BOX").unwrap();
    let output = Command::new("docker").args(["exec", &name, "sh", "-c", command]).output().unwrap();
    assert!(output.status.success(), "{command} : {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "demande les conteneurs de scripts/test-ftp.sh"]
async fn les_vrais_serveurs_ftp() {
    let first: u16 = std::env::var("VORTEX_TEST_FTP").unwrap().parse().unwrap();
    for (index, server) in ["vsftpd", "proftpd", "pure-ftpd"].into_iter().enumerate() {
        for protocol in [Protocol::Ftp, Protocol::Ftps] {
            eprintln!("{server}, {protocol:?}");
            let port = first + u16::try_from(index).unwrap();
            in_box(
                "rm -rf /home/vortex/* && cd /home/vortex && mkdir -p 'mon dossier' garde && echo a > garde/a && ln -s /home/vortex/garde lien && echo caché > .cache && chown -R vortex: .",
            );
            let mut bench = Bench::new(protocol, port).await;
            let home = bench.remote.list(None).await.unwrap();
            let entry = |name: &str| home.entries.iter().find(|entry| entry.name == name).unwrap();
            assert_eq!(home.path.trim_end_matches('/'), "/home/vortex");
            assert_eq!((entry("lien").link, entry("lien").kind), (true, FileKind::Folder));
            assert!(entry(".cache").hidden && entry("mon dossier").kind == FileKind::Folder);
            assert_eq!(entry("garde").mode, Some(0o755));

            // Un dossier entier, avec assez de fichiers pour épuiser des tickets TLS à usage unique.
            fs::create_dir_all(bench.path("lot/sous dossier")).unwrap();
            for number in 0..25 {
                fs::write(
                    bench.path(&format!("lot/sous dossier/été [{number}] *.txt")),
                    "x".repeat(number * 5000),
                )
                .unwrap();
            }
            let sent = bench.send("lot", "/home/vortex/mon dossier", None).await;
            assert_eq!((sent.status, sent.files_done), (TransferStatus::Done, 25), "{:?}", sent.error);
            let got = bench.fetch("/home/vortex/mon dossier/lot", "recu").await;
            assert_eq!((got.status, got.files_done), (TransferStatus::Done, 25), "{:?}", got.error);
            let last = fs::read(bench.path("recu/lot/sous dossier/été [24] *.txt")).unwrap();
            assert_eq!(last.len(), 120_000);
            assert_eq!(in_box("find /home/vortex -name '.*.vortex' | wc -l").trim(), "0");

            // Texte, droits, remplacement et noms.
            let remote = &bench.remote;
            remote.create_file("/home/vortex/note.txt").await.unwrap();
            assert_eq!(
                remote.create_file("/home/vortex/note.txt").await.unwrap_err().code,
                ErrorCode::FileConflict
            );
            remote.set_mode("/home/vortex/note.txt", 0o600).await.unwrap();
            let version = remote.read_text("/home/vortex/note.txt").await.unwrap().version;
            remote.write_text("/home/vortex/note.txt", "bonjour", false, Some(version)).await.unwrap();
            assert_eq!(
                in_box("cat /home/vortex/note.txt; stat -c ' %a' /home/vortex/note.txt").trim(),
                "bonjour 600"
            );
            remote.rename("/home/vortex/note.txt", "/home/vortex/mon dossier/n.txt").await.unwrap();
            assert_eq!(remote.read_text("/home/vortex/mon dossier/n.txt").await.unwrap().text, "bonjour");
            let absent = remote.read_text("/home/vortex/note.txt").await.unwrap_err();
            assert_eq!(absent.code, ErrorCode::NotFound);

            // Copie sur le même serveur : lecture et écriture en même temps.
            let side = || Side::Remote(bench.remote.clone());
            let paths = vec!["/home/vortex/mon dossier/lot".to_owned()];
            let order = Order {
                source: side(),
                paths,
                target: side(),
                folder: "/home/vortex/garde".into(),
                conflict: None,
            };
            let copied = bench.copy(order).await;
            assert_eq!(copied.status, TransferStatus::Done, "{:?}", copied.error);

            // Supprimer un lien ne touche pas à ce qu'il désigne.
            bench.remote.delete("/home/vortex/lien").await.unwrap();
            assert_eq!(in_box("cat /home/vortex/garde/a").trim(), "a");
            bench.remote.delete("/home/vortex/mon dossier").await.unwrap();
            assert_eq!(in_box("ls /home/vortex").trim(), "garde");
            bench.desk.sessions.close("f");
            bench.screen.ended().await;
        }
    }
}
