//! Sessions contre un vrai serveur OpenSSH, lancé sur cette machine le temps du test.
//! Sans `sshd` installé, ces tests ne vérifient rien et le disent.

mod files;
mod ftp;
mod plain;
mod rdp;
mod tools;
mod vnc;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::timeout;

use super::*;
use crate::ssh::dialogue::{Question, Secret};
use crate::storage::{AuthMethod, ConnectionDraft, SecretCategory};
use crate::vault::{SecretContent, SecretDraft, Vault};

const MASTER: &str = "un mot de passe maître";

const SSHD: &str = "/usr/sbin/sshd";

struct Server {
    process: Child,
    port: u16,
    extra: String,
    dir: tempfile::TempDir,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn keygen(path: &Path, passphrase: &str) {
    let done = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", passphrase, "-f"])
        .arg(path)
        .status()
        .unwrap();
    assert!(done.success());
}

impl Server {
    fn start(extra: &str) -> Option<Self> {
        if !Path::new(SSHD).exists() {
            eprintln!("sshd absent : test sans effet");
            return None;
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        keygen(&path.join("host"), "");
        keygen(&path.join("user"), "");
        keygen(&path.join("locked"), "ouvre-toi");
        let keys = ["user.pub", "locked.pub"].map(|name| fs::read_to_string(path.join(name)).unwrap());
        fs::write(path.join("authorized"), keys.concat()).unwrap();
        let port = free_port();
        let mut server = Self { process: Self::spawn(path, port, extra), port, dir, extra: extra.to_owned() };
        server.wait();
        Some(server)
    }

    /// Le shell ne lit ni n'écrit rien dans le dossier personnel.
    fn spawn(path: &Path, port: u16, extra: &str) -> Child {
        let dir = path.display();
        let config = format!(
            "Port {port}\nListenAddress 127.0.0.1\nHostKey {dir}/host\nAuthorizedKeysFile {dir}/authorized\n\
             PidFile none\nStrictModes no\nUsePAM no\nPasswordAuthentication no\n\
             KbdInteractiveAuthentication no\n{extra}\n\
             ForceCommand exec env -i HOME={dir} TERM=xterm PATH=/usr/bin:/bin PS1='pret> ' /bin/sh -i\n"
        );
        fs::write(path.join("config"), config).unwrap();
        let log = fs::File::create(path.join("log")).unwrap();
        Command::new(SSHD)
            .args(["-D", "-e", "-f"])
            .arg(path.join("config"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .unwrap()
    }

    fn wait(&mut self) {
        for _ in 0..100 {
            // Son propre journal fait foi : un autre serveur de test pourrait répondre sur ce port.
            if self.log().contains("Server listening") {
                return;
            }
            // Port pris entre-temps par un autre test.
            if self.process.try_wait().unwrap().is_some() {
                self.port = free_port();
                self.process = Self::spawn(self.dir.path(), self.port, &self.extra);
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        panic!("sshd ne démarre pas : {}", self.log());
    }

    fn log(&self) -> String {
        fs::read_to_string(self.dir.path().join("log")).unwrap_or_default()
    }

    fn change_host_key(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
        fs::remove_file(self.path("host")).unwrap();
        keygen(&self.path("host"), "");
        self.process = Self::spawn(self.dir.path(), self.port, "");
        self.wait();
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn draft(&self, name: &str) -> ConnectionDraft {
        let mut draft = crate::storage::sample(name, "127.0.0.1");
        draft.port = self.port;
        draft.username = Some(user());
        draft.auth_method = AuthMethod::Key;
        draft.options.key_path = Some(self.path("user").display().to_string());
        draft
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn user() -> String {
    String::from_utf8(Command::new("id").arg("-un").output().unwrap().stdout).unwrap().trim().to_owned()
}

enum Seen {
    Event(SessionEvent),
    Output(Vec<u8>),
}

struct TestSink(UnboundedSender<Seen>);

impl Sink for TestSink {
    fn event(&self, event: SessionEvent) -> bool {
        self.0.send(Seen::Event(event)).is_ok()
    }
    fn output(&self, bytes: Vec<u8>) -> bool {
        self.0.send(Seen::Output(bytes)).is_ok()
    }
}

/// Une interface réduite à l'essentiel.
struct Screen {
    id: String,
    sessions: Arc<Sessions>,
    seen: UnboundedReceiver<Seen>,
    text: String,
    acknowledge: bool,
}

fn typed(value: Secret) -> Answer {
    Answer::Text { value, save: false }
}

struct Desk {
    sessions: Arc<Sessions>,
    database: Arc<Database>,
    vault: Arc<Vault>,
    home: PathBuf,
}

impl Desk {
    fn new(server: &Server) -> Self {
        Self::at(server.path("home"))
    }

    fn at(home: PathBuf) -> Self {
        let database = Arc::new(Database::in_memory().unwrap());
        let vault = Arc::new(Vault::new(database.clone(), || {}));
        Self { sessions: Arc::default(), database, vault, home }
    }

    fn create_vault(&self) {
        self.vault.create(&Secret::new(MASTER)).unwrap();
    }

    fn open(&self, id: &str, connection: &str, share: Option<&str>) -> Screen {
        let purpose = Purpose::Terminal { connection_id: connection.into(), share: share.map(str::to_owned) };
        self.start(id, self.database.route(connection).unwrap(), purpose)
    }

    fn start(&self, id: &str, route: Route, purpose: Purpose) -> Screen {
        let (sender, seen) = unbounded_channel();
        let request = Request { id: id.into(), route, purpose, size: Size { columns: 80, rows: 24 } };
        let context =
            Context { database: self.database.clone(), home: self.home.clone(), secrets: self.vault.clone() };
        self.sessions.open(request, context, Arc::new(TestSink(sender))).unwrap();
        Screen {
            id: id.into(),
            sessions: self.sessions.clone(),
            seen,
            text: String::new(),
            acknowledge: true,
        }
    }

    fn states(&self) -> Vec<SessionState> {
        self.database.session_history().unwrap().into_iter().map(|record| record.state).collect()
    }
}

impl Screen {
    /// Prochain événement autre qu'une étape. La sortie s'accumule dans `text`.
    async fn event(&mut self) -> SessionEvent {
        loop {
            match self.next().await {
                Some(SessionEvent::Step { .. }) | None => {}
                Some(event) => return event,
            }
        }
    }

    async fn next(&mut self) -> Option<SessionEvent> {
        match timeout(Duration::from_secs(20), self.seen.recv()).await {
            Ok(Some(Seen::Event(event))) => Some(event),
            Ok(Some(Seen::Output(bytes))) => {
                if self.acknowledge {
                    self.sessions.acknowledge(&self.id, bytes.len());
                }
                self.text.push_str(&String::from_utf8_lossy(&bytes));
                None
            }
            _ => panic!("rien reçu, écran : {}", &self.text[self.text.len().saturating_sub(300)..]),
        }
    }

    async fn until(&mut self, expected: &str) {
        while !self.text.contains(expected) {
            if let Some(event) = self.next().await {
                panic!("attendait « {expected} », reçu {event:?}");
            }
        }
        self.text.clear();
    }

    async fn password_prompt(&mut self) -> Option<crate::ssh::PasswordPrompt> {
        match self.event().await {
            SessionEvent::PasswordPrompt { prompt } => prompt,
            other => panic!("attendait une demande de mot de passe, reçu {other:?}"),
        }
    }

    async fn question(&mut self) -> (u32, Question) {
        match self.event().await {
            SessionEvent::Question { id, question } => (id, question),
            other => panic!("attendait une question, reçu {other:?}"),
        }
    }

    fn answer(&self, id: u32, answer: Answer) {
        self.sessions.answer(&self.id, id, answer).unwrap();
    }

    async fn trust(&mut self) {
        let (id, question) = self.question().await;
        assert!(matches!(question, Question::HostKey { .. }), "{question:?}");
        self.answer(id, Answer::Trust);
    }

    async fn connected(&mut self) -> crate::ssh::dialogue::Connected {
        match self.event().await {
            SessionEvent::Connected { info } => info,
            other => panic!("attendait la connexion, reçu {other:?}"),
        }
    }

    async fn ended(&mut self) -> (Outcome, Option<u32>, Option<AppError>, Option<HostKeyAlert>) {
        match self.event().await {
            SessionEvent::Ended { outcome, exit_status, error, host_key } => {
                (outcome, exit_status, error, host_key)
            }
            other => panic!("attendait la fin, reçu {other:?}"),
        }
    }

    fn type_line(&self, line: &str) {
        self.sessions.write(&self.id, format!("{line}\r")).unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn une_session_s_ouvre_repond_et_rend_son_code_de_fin() {
    let Some(server) = Server::start("") else { return };
    let desk = Desk::new(&server);
    let web = desk.database.save_connection(None, server.draft("web")).unwrap();
    let mut screen = desk.open("s1", &web, None);
    let (id, question) = screen.question().await;
    let Question::HostKey { fingerprint, address, .. } = question else { panic!("{question:?}") };
    let shown = Command::new("ssh-keygen").arg("-lf").arg(server.path("host.pub")).output().unwrap();
    assert!(String::from_utf8_lossy(&shown.stdout).contains(&fingerprint), "{fingerprint}");
    assert_eq!(address, format!("127.0.0.1:{}", server.port));
    // Rien n'est parti avant l'accord.
    assert!(!server.log().contains("Accepted"), "{}", server.log());
    assert!(desk.database.host_keys("127.0.0.1", server.port).unwrap().is_empty());
    screen.answer(id, Answer::Trust);
    let info = screen.connected().await;
    assert_eq!((info.address.as_deref(), info.fingerprint), (Some("127.0.0.1"), Some(fingerprint)));

    screen.until("pret> ").await;
    screen.type_line("echo $((40+2))-$TERM");
    screen.until("42-xterm").await;
    desk.sessions.resize("s1", Size { columns: 133, rows: 41 }).unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    screen.type_line("stty size");
    screen.until("41 133").await;
    assert_eq!((desk.sessions.open_count(), desk.states()), (1, vec![SessionState::Active]));
    screen.type_line("exit 7");
    let (outcome, status, error, _) = screen.ended().await;
    assert_eq!((outcome, status, error.is_none()), (Outcome::Closed, Some(7), true));
    assert_eq!((desk.sessions.open_count(), desk.states()), (0, vec![SessionState::Closed]));

    // La clé est connue : plus aucune question.
    let mut again = desk.open("s1", &web, None);
    again.connected().await;
    // Un second panneau réutilise la connexion : une seule identification de plus au total.
    let mut split = desk.open("s2", &web, Some("s1"));
    split.connected().await;
    split.until("pret> ").await;
    assert_eq!(server.log().matches("Accepted publickey").count(), 2, "{}", server.log());
    // Fermer le premier ne coupe pas le second.
    desk.sessions.close("s1");
    assert_eq!(again.ended().await.0, Outcome::Closed);
    split.type_line("echo $((1+1))-vivant");
    split.until("2-vivant").await;
    desk.sessions.close_all();
    assert_eq!(split.ended().await.0, Outcome::Closed);
}

#[tokio::test(flavor = "multi_thread")]
async fn une_cle_d_hote_changee_bloque_jusqu_au_remplacement_explicite() {
    let Some(mut server) = Server::start("") else { return };
    let desk = Desk::new(&server);
    let web = desk.database.save_connection(None, server.draft("web")).unwrap();
    let mut screen = desk.open("s", &web, None);
    screen.trust().await;
    let first = screen.connected().await.fingerprint.unwrap();
    screen.until("pret> ").await;
    // Le processus du serveur disparaît, comme lors d'une panne.
    screen.type_line("kill -9 $PPID");
    server.change_host_key();
    assert_eq!(screen.ended().await.0, Outcome::Interrupted);

    let mut screen = desk.open("s", &web, None);
    let (outcome, _, error, alert) = screen.ended().await;
    let alert = alert.unwrap();
    assert_eq!((outcome, error.unwrap().code), (Outcome::Failed, ErrorCode::SshHostKey));
    assert_eq!(alert.known[0].fingerprint, first);
    assert_ne!(alert.fingerprint, first);
    assert!(!server.log().contains("Accepted"), "{}", server.log());
    assert_eq!(desk.states(), [SessionState::Failed, SessionState::Interrupted]);

    // Seule l'empreinte affichée peut être acceptée.
    assert!(desk.sessions.replace_host_key("s", &first, &desk.database).is_err());
    desk.sessions.replace_host_key("s", &alert.fingerprint, &desk.database).unwrap();
    let mut screen = desk.open("s", &web, None);
    assert_eq!(screen.connected().await.fingerprint, Some(alert.fingerprint));
}

#[tokio::test(flavor = "multi_thread")]
async fn un_bastion_est_traverse_avec_ses_propres_verifications() {
    let (Some(bastion), Some(target)) = (Server::start(""), Server::start("")) else { return };
    let desk = Desk::new(&target);
    let gate = desk.database.save_connection(None, bastion.draft("bastion")).unwrap();
    let mut draft = target.draft("cible");
    draft.jump_connection_id = Some(gate);
    draft.options.key_path = Some(target.path("locked").display().to_string());
    draft.options.startup_command = Some("echo $((20+3))-demarrage".into());
    let web = desk.database.save_connection(None, draft).unwrap();
    let mut screen = desk.open("s", &web, None);
    for port in [bastion.port, target.port] {
        let (id, question) = screen.question().await;
        assert!(
            matches!(&question, Question::HostKey { address, .. } if address.ends_with(&port.to_string()))
        );
        screen.answer(id, Answer::Trust);
    }
    for (attempt, refused) in [("non", false), ("ouvre-toi", true)] {
        let (id, question) = screen.question().await;
        assert!(
            matches!(&question, Question::Passphrase { refused: r, .. } if *r == refused),
            "{question:?}"
        );
        screen.answer(id, typed(Secret::new(attempt)));
    }
    let info = screen.connected().await;
    assert_eq!((info.address, info.via), (None, vec!["bastion".to_owned()]));
    screen.until("23-demarrage").await;
    drop(bastion);
    // Tuer le serveur d'écoute ne coupe pas les connexions ouvertes : la session vit encore.
    screen.type_line("echo $((2+2))-encore");
    screen.until("4-encore").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn une_sortie_sans_fin_ralentit_et_s_interrompt() {
    let Some(server) = Server::start("") else { return };
    let desk = Desk::new(&server);
    let web = desk.database.save_connection(None, server.draft("web")).unwrap();
    let mut screen = desk.open("s", &web, None);
    screen.trust().await;
    screen.connected().await;
    screen.until("pret> ").await;
    // L'affichage ne suit plus : la lecture s'arrête d'elle-même.
    screen.acknowledge = false;
    screen.type_line("yes");
    tokio::time::sleep(Duration::from_secs(2)).await;
    let mut received = 0;
    while let Ok(seen) = screen.seen.try_recv() {
        if let Seen::Output(bytes) = seen {
            received += bytes.len();
        }
    }
    assert!((1024 * 1024..1400 * 1024).contains(&received), "{received}");
    screen.acknowledge = true;
    desk.sessions.acknowledge("s", received);
    desk.sessions.write("s", "\u{3}".into()).unwrap();
    screen.until("pret> ").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn les_echecs_s_expliquent() {
    let Some(server) = Server::start("") else { return };
    let desk = Desk::new(&server);
    let test = |id: &str, draft: ConnectionDraft| {
        desk.start(id, desk.database.draft_route(None, draft).unwrap(), Purpose::Test)
    };
    let mut good = test("test", server.draft("web"));
    good.trust().await;
    good.connected().await;
    assert_eq!(good.ended().await.0, Outcome::Closed);
    // Un essai ne laisse pas de trace dans l'historique.
    assert!(desk.states().is_empty());

    let mut password = server.draft("web");
    password.auth_method = AuthMethod::Password;
    let error = test("a", password).ended().await.2.unwrap();
    assert_eq!(error.code, ErrorCode::SshAuthentication);
    assert!(error.action.unwrap().contains("clé SSH"));

    let mut stranger = server.draft("web");
    keygen(&server.path("stranger"), "");
    stranger.options.key_path = Some(server.path("stranger").display().to_string());
    assert_eq!(test("b", stranger).ended().await.2.unwrap().code, ErrorCode::SshAuthentication);

    let mut public = server.draft("web");
    public.options.key_path = Some(server.path("user.pub").display().to_string());
    assert_eq!(test("c", public).ended().await.2.unwrap().code, ErrorCode::SshKeyFile);

    let mut closed = server.draft("web");
    closed.port = 1;
    assert_eq!(test("d", closed).ended().await.2.unwrap().code, ErrorCode::SshUnreachable);

    // Un port muet : l'abandon est immédiat.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut mute = server.draft("web");
    mute.port = silent.local_addr().unwrap().port();
    let mut waiting = test("e", mute);
    tokio::time::sleep(Duration::from_millis(100)).await;
    desk.sessions.close("e");
    let (outcome, _, error, _) =
        timeout(Duration::from_secs(1), waiting.ended()).await.expect("abandon trop lent");
    assert_eq!((outcome, error.is_none()), (Outcome::Closed, true));
}

#[tokio::test(flavor = "multi_thread")]
async fn une_phrase_secrete_retenue_n_est_plus_demandee() {
    let Some(server) = Server::start("") else { return };
    let desk = Desk::new(&server);
    desk.create_vault();
    let mut draft = server.draft("web");
    draft.options.key_path = Some(server.path("locked").display().to_string());
    let web = desk.database.save_connection(None, draft).unwrap();
    let mut screen = desk.open("s", &web, None);
    screen.trust().await;
    // Une réponse refusée n'est jamais enregistrée.
    for (attempt, seen) in [("non", false), ("ouvre-toi", true)] {
        let (id, question) = screen.question().await;
        assert!(
            matches!(question, Question::Passphrase { refused, can_save: true, stored: None, .. } if refused == seen)
        );
        screen.answer(id, Answer::Text { value: Secret::new(attempt), save: true });
    }
    let SessionEvent::Remembered { error: None, .. } = screen.event().await else { panic!("non retenue") };
    screen.connected().await;
    let entries = desk.database.secrets().unwrap();
    assert_eq!((entries.len(), entries[0].versions.len()), (1, 1));

    // Coffre verrouillé : la connexion l'attend, puis se fait sans autre question.
    desk.vault.lock();
    let mut second = desk.open("t", &web, None);
    let (id, question) = second.question().await;
    assert!(matches!(question, Question::Unlock { secret, .. } if secret == entries[0].name));
    desk.vault.unlock(&Secret::new(MASTER)).unwrap();
    second.answer(id, Answer::Unlocked);
    second.connected().await;

    // On peut aussi ne pas le déverrouiller.
    desk.vault.lock();
    let mut third = desk.open("u", &web, None);
    let (id, _) = third.question().await;
    third.answer(id, Answer::Manual);
    let (id, question) = third.question().await;
    assert!(matches!(question, Question::Passphrase { refused: false, stored: Some(_), .. }));
    third.answer(id, typed(Secret::new("ouvre-toi")));
    third.connected().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn une_cle_du_coffre_identifie_sans_fichier() {
    let Some(server) = Server::start("") else { return };
    let desk = Desk::new(&server);
    desk.create_vault();
    let content = SecretContent {
        value: Secret::new(fs::read_to_string(server.path("locked")).unwrap()),
        passphrase: Some(Secret::new("ouvre-toi")),
        notes: None,
    };
    let draft = SecretDraft {
        name: "deploy".into(),
        category: SecretCategory::SshKey,
        username: None,
        content: Some(content),
    };
    let key = desk.vault.save(None, draft).unwrap();
    let mut draft = server.draft("web");
    draft.options.key_path = None;
    draft.login_secret_id = Some(key);
    let web = desk.database.save_connection(None, draft).unwrap();
    let mut screen = desk.open("s", &web, None);
    screen.trust().await;
    screen.connected().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn un_secret_ne_repond_qu_a_la_question_affichee() {
    let Some(server) = Server::start("") else { return };
    let desk = Desk::new(&server);
    let web = desk.database.save_connection(None, server.draft("web")).unwrap();
    let mut screen = desk.open("s", &web, None);
    screen.trust().await;
    screen.connected().await;
    screen.until("pret> ").await;
    let password = Secret::new("s3cret");
    // Rien n'attend de mot de passe : il finirait dans l'historique du shell.
    assert!(desk.sessions.answer_prompt("s", 1, &password).is_err());

    let ask = "stty -echo; printf '[sudo] password for %s: ' bob; read p; stty echo; echo \"recu=$p.\"";
    screen.type_line(ask);
    let prompt = screen.password_prompt().await.unwrap();
    assert_eq!((prompt.sudo, prompt.user.as_deref()), (true, Some("bob")));
    assert!(desk.sessions.answer_prompt("s", prompt.id, &Secret::new("a\nrm")).is_err());
    assert_eq!(desk.sessions.answer_prompt("s", prompt.id, &password).unwrap(), Some(web));
    assert!(screen.password_prompt().await.is_none());
    screen.until("recu=s3cret.").await;

    // Une saisie commencée à la main retire la proposition.
    screen.type_line(ask);
    let prompt = screen.password_prompt().await.unwrap();
    desk.sessions.write("s", "x".into()).unwrap();
    assert!(desk.sessions.answer_prompt("s", prompt.id, &password).is_err());
}

/// Mot de passe, questions du serveur et algorithmes anciens demandent un compte à part :
/// `VORTEX_TEST_SSH=hôte:port` désigne le conteneur de `scripts/test-ssh.sh`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "demande le conteneur de scripts/test-ssh.sh"]
async fn les_mots_de_passe_sont_demandes_puis_redemandes() {
    let address = std::env::var("VORTEX_TEST_SSH").expect("VORTEX_TEST_SSH");
    let port: u16 = address.rsplit(':').next().unwrap().parse().unwrap();
    let desk = Desk::at(PathBuf::from("/nulle-part"));
    for port in [port, port + 1] {
        let mut draft = crate::storage::sample("web", "127.0.0.1");
        draft.port = port;
        draft.username = None;
        draft.auth_method = AuthMethod::Password;
        let web = desk.database.save_connection(None, draft).unwrap();
        let mut screen = desk.open("s", &web, None);
        screen.trust().await;
        let (id, question) = screen.question().await;
        assert!(matches!(question, Question::Username { .. }));
        screen.answer(id, typed(Secret::new("vortex")));
        for attempt in ["faux", "essai-vortex"] {
            let (id, question) = screen.question().await;
            let value = Secret::new(attempt);
            match question {
                // Posée par le serveur ou par le protocole, c'est la même question.
                Question::Password { refused, .. } => {
                    assert_eq!(refused, attempt != "faux");
                    screen.answer(id, typed(value));
                }
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(screen.connected().await.username, "vortex");
        screen.type_line("echo $((6*7))-ok");
        screen.until("42-ok").await;
        desk.sessions.close("s");
        screen.ended().await;
    }
    // Un serveur ancien est refusé, sauf accord donné pour cette connexion.
    let mut old = crate::storage::sample("ancien", "127.0.0.1");
    old.port = port + 2;
    old.username = Some("vortex".into());
    old.auth_method = AuthMethod::Password;
    let route = |draft| desk.database.draft_route(None, draft).unwrap();
    let error = desk.start("o", route(old.clone()), Purpose::Test).ended().await.2.unwrap();
    assert_eq!(error.code, ErrorCode::SshProtocol);
    assert!(error.message.contains("algorithmes anciens"), "{}", error.message);
    old.options.legacy_algorithms = true;
    let mut screen = desk.start("o", route(old), Purpose::Test);
    screen.trust().await;
    let (id, _) = screen.question().await;
    screen.answer(id, typed(Secret::new("essai-vortex")));
    screen.connected().await;
}

/// L'agent se choisit par une variable d'environnement : ce test se relance lui-même avec la sienne,
/// pour ne jamais toucher à celui de l'utilisateur.
#[test]
fn l_agent_ssh_signe_sans_donner_ses_cles() {
    if !Path::new(SSHD).exists() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("agent");
    let mut agent =
        Command::new("ssh-agent").arg("-D").arg("-a").arg(&socket).stdout(Stdio::null()).spawn().unwrap();
    while !socket.exists() {
        std::thread::sleep(Duration::from_millis(20));
    }
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "sessions::tests::agent_isole"])
        .env("SSH_AUTH_SOCK", &socket)
        .output()
        .unwrap();
    let _ = agent.kill();
    let _ = agent.wait();
    let text = String::from_utf8_lossy(&result.stdout);
    assert!(result.status.success() && text.contains("1 passed"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "lancé par l_agent_ssh_signe_sans_donner_ses_cles"]
async fn agent_isole() {
    let server = Server::start("").unwrap();
    let desk = Desk::new(&server);
    let mut draft = server.draft("web");
    draft.auth_method = AuthMethod::Agent;
    let test =
        |id: &str| desk.start(id, desk.database.draft_route(None, draft.clone()).unwrap(), Purpose::Test);
    let mut empty = test("vide");
    empty.trust().await;
    assert_eq!(empty.ended().await.2.unwrap().code, ErrorCode::SshAgent);
    keygen(&server.path("other"), "");
    for key in ["other", "user"] {
        assert!(Command::new("ssh-add").arg("-q").arg(server.path(key)).status().unwrap().success());
    }
    let mut screen = test("agent");
    screen.connected().await;
    assert_eq!(screen.ended().await.0, Outcome::Closed);
}

/// Lancé par `scripts/test-ssh.sh`, avec un compte par shell.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "demande un serveur préparé"]
async fn les_couleurs_s_ajoutent_sans_laisser_de_trace() {
    let address = std::env::var("VORTEX_TEST_SSH").expect("adresse du serveur");
    let (host, port) = address.rsplit_once(':').unwrap();
    let home = tempfile::tempdir().unwrap();
    let desk = Desk::at(home.path().into());
    let mut trusted = false;
    let mut shown = Vec::new();
    for user in ["avec-bash", "avec-zsh", "avec-sh", "avec-style", "avec-fish", "avec-menu"] {
        let mut draft = crate::storage::sample(user, host);
        (draft.port, draft.username) = (port.parse().unwrap(), Some(user.into()));
        draft.auth_method = AuthMethod::Password;
        let id = desk.database.save_connection(None, draft).unwrap();
        let mut screen = desk.open(user, &id, None);
        if !trusted {
            screen.trust().await;
            trusted = true;
        }
        let (question, _) = screen.question().await;
        screen.answer(question, typed(Secret::new("essai-vortex")));
        screen.connected().await;
        // Le temps de l'invite et des réglages.
        let limit = tokio::time::Instant::now() + Duration::from_millis(2500);
        while let Ok(Some(Seen::Output(bytes))) = tokio::time::timeout_at(limit, screen.seen.recv()).await {
            screen.text.push_str(&String::from_utf8_lossy(&bytes));
        }
        let start = std::mem::take(&mut screen.text);
        assert!(!start.contains("vortex_c") && !start.contains("7777"), "{user} : {start:?}");
        if user == "avec-menu" {
            assert!(start.ends_with("Votre choix : "), "{start:?}");
            screen.type_line("7");
            screen.until("choix=7.").await;
            continue;
        }
        screen.type_line(if user == "avec-fish" {
            "ls -d /etc; echo fi''n"
        } else {
            "ls -d /etc; echo fi''n; alias; history 3"
        });
        screen.type_line("exit");
        while !matches!(screen.next().await, Some(SessionEvent::Ended { .. })) {}
        shown.push((user, start, screen.text));
    }
    for (user, start, after) in &shown {
        println!("== {user}\n{start:?}\n{after:?}");
    }
    for (user, start, after) in shown {
        let marked = start.contains("\x1b]133;B");
        assert_eq!(marked, ["avec-bash", "avec-zsh", "avec-style"].contains(&user), "{user}");
        assert!(user == "avec-zsh" || !after.contains("vortex_c"), "{user} : historique");
        if user != "avec-fish" {
            assert!(
                after.contains("\x1b[01;34m/etc") || after.contains("\x1b[1;34m/etc"),
                "{user} : {after:?}"
            );
        }
        match user {
            "avec-bash" => assert!(start.contains("\x1b[1;32mavec-bash\x1b[0m"), "{start:?}"),
            "avec-style" => assert!(start.contains("\x1b[35mperso\x1b[0m"), "{start:?}"),
            _ => {}
        }
    }
}

/// Le parcours complet : enregistrer le mot de passe à la première connexion, ne plus le retaper,
/// puis le donner à `sudo` d'un geste. Lancé par `scripts/test-ssh.sh`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "demande un serveur préparé"]
async fn le_coffre_repond_a_la_connexion_et_a_sudo() {
    let address = std::env::var("VORTEX_TEST_SSH").expect("VORTEX_TEST_SSH");
    let port: u16 = address.rsplit(':').next().unwrap().parse().unwrap();
    for port in [port, port + 1] {
        let desk = Desk::at(PathBuf::from("/nulle-part"));
        desk.create_vault();
        let mut draft = crate::storage::sample("web", "127.0.0.1");
        draft.port = port;
        draft.username = Some("admin".into());
        // Méthode laissée au choix : l'enregistrement la fixe.
        let web = desk.database.save_connection(None, draft).unwrap();
        let mut screen = desk.open("s", &web, None);
        screen.trust().await;
        let (id, question) = screen.question().await;
        assert!(matches!(question, Question::Method { .. }));
        screen.answer(id, Answer::Method { method: AuthMethod::Password, key_path: None });
        let (id, _) = screen.question().await;
        screen.answer(id, Answer::Text { value: Secret::new("essai-vortex"), save: true });
        assert!(matches!(screen.event().await, SessionEvent::Remembered { error: None, .. }));
        screen.connected().await;
        desk.sessions.close("s");
        screen.ended().await;

        let mut screen = desk.open("s", &web, None);
        screen.connected().await;
        let secret = desk.database.secrets().unwrap().remove(0);
        assert_eq!(secret.name, "admin@web");
        for shell in ["sudo -k whoami", "LC_ALL=fr_FR.UTF-8 sudo -k whoami"] {
            screen.type_line(shell);
            let prompt = screen.password_prompt().await.unwrap();
            assert_eq!((prompt.sudo, prompt.user.as_deref()), (true, Some("admin")), "{}", prompt.text);
            let password = desk.vault.content(&secret.id, None).unwrap().value;
            // D'abord un mauvais mot de passe : sudo repose sa question, sous un autre numéro.
            desk.sessions.answer_prompt("s", prompt.id, &Secret::new("faux")).unwrap();
            assert!(screen.password_prompt().await.is_none());
            let again = screen.password_prompt().await.unwrap();
            assert_ne!(again.id, prompt.id);
            desk.sessions.answer_prompt("s", again.id, &password).unwrap();
            assert!(screen.password_prompt().await.is_none());
            screen.until("root").await;
        }
        assert!(!screen.text.contains("essai-vortex"));

        // Le mot de passe change sur le serveur : l'ancien n'est essayé qu'une fois, puis remplacé.
        let draft = SecretDraft {
            name: secret.name.clone(),
            category: secret.category,
            username: secret.username.clone(),
            content: Some(SecretContent::of(Secret::new("perime"))),
        };
        desk.vault.save(Some(&secret.id), draft).unwrap();
        let mut screen = desk.open("t", &web, None);
        let (id, question) = screen.question().await;
        assert!(
            matches!(question, Question::Password { refused: true, stored: Some(name), .. } if name == secret.name)
        );
        screen.answer(id, Answer::Text { value: Secret::new("essai-vortex"), save: true });
        assert!(matches!(screen.event().await, SessionEvent::Remembered { error: None, .. }));
        screen.connected().await;
        let entries = desk.database.secrets().unwrap();
        assert_eq!((entries.len(), entries[0].versions.len()), (1, 3));
    }
}
