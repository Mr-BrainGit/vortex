//! Bureau à distance contre de vrais serveurs : `scripts/test-rdp.sh` lance xrdp et FreeRDP.

use super::*;
use crate::ssh::Share;
use crate::ssh::dialogue::ClipboardState;
use crate::storage::Protocol;

const NEXT: [u8; 10] = [3, 1, 0, 0, 0, 0, 0, 0, 0, 0];

/// L'interface réduite à l'image : elle la reçoit, puis demande la suite.
struct Viewer {
    screen: Screen,
    bytes: Vec<u8>,
    size: (usize, usize),
    pixels: Vec<u8>,
    copied: Vec<String>,
    /// Le dernier texte copié là-bas doit rejoindre le presse-papiers d'ici.
    shared: bool,
}

impl Viewer {
    fn send(&self, bytes: &[u8]) {
        self.screen.sessions.send("r", bytes.to_vec()).unwrap();
    }

    /// Un texte tapé, puis Entrée.
    fn line(&self, text: &str) {
        for symbol in text.chars().map(u32::from).chain([0xff0d]) {
            let position = if symbol == 0xff0d { 0x1c } else { 0x10 };
            for down in [1, 0] {
                let [_, _, high, low] = symbol.to_be_bytes();
                self.send(&[255, 0, 0, down, 0, 0, high, low, 0, 0, 0, position]);
            }
        }
    }

    fn number(&self, at: usize) -> usize {
        usize::from(u16::from_be_bytes([self.bytes[at], self.bytes[at + 1]]))
    }

    fn resize(&mut self, width: usize, height: usize) {
        self.size = (width, height);
        self.pixels = vec![0; width * height * 4];
    }

    /// Lit une image complète, si elle est arrivée.
    fn draw(&mut self) -> bool {
        if self.bytes.len() < 4 {
            return false;
        }
        let mut at = 4;
        for _ in 0..self.number(2) {
            if self.bytes.len() < at + 12 {
                return false;
            }
            let [x, y, w, h] = [0, 2, 4, 6].map(|offset| self.number(at + offset));
            let kind = i32::from_be_bytes(self.bytes[at + 8..at + 12].try_into().unwrap());
            at += 12;
            match kind {
                -258 => {}
                -223 => self.resize(w, h),
                0x574d_5664 => at += 2 + w * h * 4,
                0 => {
                    if self.bytes.len() < at + w * h * 4 {
                        return false;
                    }
                    for row in 0..h {
                        let (from, to) = (at + row * w * 4, ((y + row) * self.size.0 + x) * 4);
                        self.pixels[to..to + w * 4].copy_from_slice(&self.bytes[from..from + w * 4]);
                    }
                    at += w * h * 4;
                }
                other => panic!("rectangle inconnu : {other}"),
            }
        }
        if self.bytes.len() < at {
            return false;
        }
        self.bytes.drain(..at);
        true
    }

    async fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let limit = tokio::time::Instant::now() + Duration::from_secs(25);
        while !done(self) {
            match tokio::time::timeout_at(limit, self.screen.seen.recv()).await {
                Ok(Some(Seen::Output(bytes))) => {
                    self.screen.sessions.acknowledge("r", bytes.len());
                    self.bytes.extend(bytes);
                    while self.draw() {
                        self.send(&NEXT);
                    }
                }
                Ok(Some(Seen::Event(SessionEvent::Copied { text, shared }))) => {
                    self.copied.push(text);
                    self.shared = shared;
                }
                Ok(Some(Seen::Event(SessionEvent::Clipboard { state }))) => {
                    assert!(matches!(state, ClipboardState::Ready | ClipboardState::Taken));
                }
                Ok(Some(Seen::Event(event))) => panic!("attendait {what}, reçu {event:?}"),
                _ => {
                    self.save(&format!("echec-{}", self.size.0));
                    panic!("attendait {what}, copié : {:?}, taille : {:?}", self.copied, self.size);
                }
            }
        }
    }

    fn colors(&self) -> usize {
        self.pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| &pixel[..3])
            .collect::<std::collections::HashSet<_>>()
            .len()
    }

    /// Part de blanc, en pour cent.
    fn white(&self) -> usize {
        let white = self.pixels.as_chunks::<4>().0.iter().filter(|pixel| pixel[..3] == [255; 3]).count();
        white * 100 / (self.size.0 * self.size.1).max(1)
    }

    /// Garde l'image dans le dossier de VORTEX_TEST_IMAGES, pour la regarder.
    fn save(&self, name: &str) {
        let Ok(folder) = std::env::var("VORTEX_TEST_IMAGES") else { return };
        let mut file = format!("P6 {} {} 255\n", self.size.0, self.size.1).into_bytes();
        file.extend(self.pixels.as_chunks::<4>().0.iter().flat_map(|pixel| &pixel[..3]));
        fs::write(Path::new(&folder).join(format!("{name}.ppm")), file).unwrap();
    }
}

async fn open(desk: &Desk, port: u16, jump: Option<String>, passwords: &[&str]) -> Viewer {
    let through = jump.is_some();
    let mut draft = crate::storage::sample("bureau", "127.0.0.1");
    (draft.protocol, draft.port, draft.username) = (Protocol::Rdp, port, Some("vortex".into()));
    draft.auth_method = AuthMethod::Password;
    draft.jump_connection_id = jump;
    let id = desk.database.save_connection(None, draft).unwrap();
    let mut screen =
        desk.start("r", desk.database.route(&id).unwrap(), Purpose::Screen { connection_id: id });
    desk.sessions.resize("r", Size { columns: 1001, rows: 700 }).unwrap();
    if through {
        let (id, question) = screen.question().await;
        assert!(matches!(question, Question::HostKey { .. }), "{question:?}");
        screen.answer(id, Answer::Trust);
    }
    let (id, question) = screen.question().await;
    assert!(matches!(question, Question::Certificate { .. }), "{question:?}");
    screen.answer(id, Answer::Trust);
    for (rank, password) in passwords.iter().enumerate() {
        let (id, question) = screen.question().await;
        let Question::Password { refused, .. } = question else { panic!("{question:?}") };
        assert_eq!(refused, rank > 0);
        screen.answer(id, typed(Secret::new(*password)));
    }
    let info = screen.connected().await;
    assert!(info.encrypted);
    assert_eq!(info.via.len(), usize::from(through));
    desk.sessions.send("r", vec![1]).unwrap();
    let mut viewer = Viewer {
        screen,
        bytes: Vec::new(),
        size: (0, 0),
        pixels: Vec::new(),
        copied: Vec::new(),
        shared: false,
    };
    while viewer.bytes.len() < 24 {
        let Some(Seen::Output(bytes)) = viewer.screen.seen.recv().await else { panic!("pas d'accueil") };
        viewer.screen.sessions.acknowledge("r", bytes.len());
        viewer.bytes.extend(bytes);
    }
    assert_eq!(&viewer.bytes[24..], b"bureau");
    viewer.resize(viewer.number(0), viewer.number(2));
    viewer.bytes.clear();
    viewer.send(&[3, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    viewer
}

fn port() -> u16 {
    std::env::var("VORTEX_TEST_RDP").unwrap().parse().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "demande le conteneur de scripts/test-rdp.sh"]
async fn un_vrai_serveur_rdp_avec_tls() {
    let home = tempfile::tempdir().unwrap();
    let desk = Desk::at(home.path().into());
    let mut viewer = open(&desk, port(), None, &["essai"]).await;
    assert_eq!(viewer.size, (1000, 700));
    viewer.until("le terminal du bureau", |viewer| viewer.white() > 80).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    // La souris désigne la fenêtre qui reçoit le clavier.
    viewer.send(&[5, 0, 1, 0, 1, 0]);
    // Clavier, puis presse-papiers du serveur vers l'interface.
    // xrdp ignore les caractères absents du clavier annoncé, qui est celui de cet ordinateur.
    viewer.line("Bonjour ~{}");
    viewer.until("le texte tapé", |viewer| viewer.copied.iter().any(|text| text == "Bonjour ~{}")).await;
    // Presse-papiers de l'interface vers le serveur.
    desk.sessions.write("r", "collé €".to_owned()).unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    viewer.line("colle");
    viewer.until("le texte collé", |viewer| viewer.copied.iter().any(|text| text == "recu collé €")).await;
    assert!(!viewer.shared);
    // Sans bouton : le texte part quand l'écran prend le clavier, juste avant la touche qui le colle.
    let share = |text: &str| Share::On(Some(Zeroizing::new(text.to_owned())));
    desk.sessions.share("r", share("tout seul")).unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    viewer.line("colle");
    viewer
        .until("le texte partagé", |viewer| viewer.copied.last().is_some_and(|t| t == "recu tout seul"))
        .await;
    assert!(viewer.shared);
    // Rien de neuf ici : la dernière copie, faite là-bas, reste en place.
    desk.sessions.share("r", share("recu tout seul")).unwrap();
    viewer.line("colle");
    viewer
        .until("la copie du serveur", |viewer| {
            viewer.copied.last().is_some_and(|t| t == "recu recu tout seul")
        })
        .await;
    desk.sessions.share("r", Share::Off).unwrap();
    viewer.save("xrdp");
    // Un ancien xrdp garde la taille de départ.
    if std::env::var_os("VORTEX_TEST_RDP_ANCIEN").is_some() {
        return;
    }
    desk.sessions.resize("r", Size { columns: 1200, rows: 640 }).unwrap();
    viewer.until("la nouvelle taille", |viewer| viewer.size == (1200, 640) && viewer.white() > 70).await;
    viewer.line("encore");
    viewer.until("la suite", |viewer| viewer.copied.iter().any(|text| text == "encore")).await;
    viewer.save("xrdp-agrandi");
    desk.sessions.close("r");
    assert_eq!(viewer.screen.ended().await.0, Outcome::Closed);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "demande le conteneur de scripts/test-rdp.sh"]
async fn un_vrai_serveur_rdp_avec_identification_prealable() {
    let home = tempfile::tempdir().unwrap();
    let desk = Desk::at(home.path().into());
    let mut viewer = open(&desk, port() + 1, None, &["faux", "essai"]).await;
    viewer.until("le bureau", |viewer| viewer.colors() > 5).await;
    viewer.save("freerdp");
    desk.sessions.close("r");
    assert_eq!(viewer.screen.ended().await.0, Outcome::Closed);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "demande le conteneur de scripts/test-rdp.sh"]
async fn un_vrai_serveur_rdp_derriere_un_bastion() {
    let Some(server) = Server::start("") else { return };
    let desk = Desk::new(&server);
    let bastion = desk.database.save_connection(None, server.draft("bastion")).unwrap();
    // Le bastion n'est joint et identifié qu'une fois, même quand le mot de passe est redemandé.
    let mut viewer = open(&desk, port() + 1, Some(bastion), &["faux", "essai"]).await;
    viewer.until("le bureau", |viewer| viewer.colors() > 5).await;
    assert_eq!(server.log().matches("Accepted publickey").count(), 1);
    desk.sessions.close("r");
    assert_eq!(viewer.screen.ended().await.0, Outcome::Closed);
}
