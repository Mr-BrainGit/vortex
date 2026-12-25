//! Écran distant. Un petit serveur, écrit ici, joue les refus ; `scripts/test-vnc.sh` essaie TigerVNC.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

use super::*;
use crate::storage::Protocol;

const PASSWORD: &str = "essai";

fn draft(port: u16) -> ConnectionDraft {
    let mut draft = crate::storage::sample("bureau", "127.0.0.1");
    (draft.protocol, draft.port, draft.username) = (Protocol::Vnc, port, None);
    draft
}

fn watch(desk: &Desk, port: u16) -> Screen {
    let id = desk.database.save_connection(None, draft(port)).unwrap();
    desk.start("v", desk.database.route(&id).unwrap(), Purpose::Screen { connection_id: id })
}

/// Un client par connexion. `serve` reçoit son rang et sa liaison, une fois la version échangée.
fn server(serve: impl Fn(usize, TcpStream) + Send + 'static) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for (rank, stream) in listener.incoming().enumerate() {
            let mut stream = stream.unwrap();
            stream.write_all(b"RFB 003.008\n").unwrap();
            let mut version = [0; 12];
            stream.read_exact(&mut version).unwrap();
            assert_eq!(&version, b"RFB 003.008\n");
            serve(rank, stream);
        }
    });
    port
}

fn read<const N: usize>(stream: &mut TcpStream) -> [u8; N] {
    let mut bytes = [0; N];
    stream.read_exact(&mut bytes).unwrap();
    bytes
}

#[tokio::test(flavor = "multi_thread")]
async fn un_mot_de_passe_vnc_refuse_est_redemande_puis_l_ecran_s_ouvre() {
    let port = server(|rank, mut stream| {
        // VeNCrypt sans certificat, que Vortex refuse, puis l'ancien mot de passe.
        stream.write_all(&[2, 19, 2]).unwrap();
        if rank == 0 {
            assert_eq!(read(&mut stream), [19]);
            stream.write_all(&[0, 2]).unwrap();
            assert_eq!(read(&mut stream), [0, 2]);
            stream.write_all(&[0, 1, 0, 0, 1, 2]).unwrap();
            return;
        }
        assert_eq!(read(&mut stream), [2]);
        stream.write_all(&[7; 16]).unwrap();
        let answer: [u8; 16] = read(&mut stream);
        if rank == 1 {
            stream.write_all(&[0, 0, 0, 1, 0, 0, 0, 3]).unwrap();
            stream.write_all(b"non").unwrap();
            return;
        }
        assert_ne!(answer, [7; 16]);
        stream.write_all(&[0, 0, 0, 0]).unwrap();
        assert_eq!(read(&mut stream), [1]);
        stream.write_all(b"image").unwrap();
        // Attend que Vortex raccroche.
        let _ = stream.read(&mut [0; 1]);
    });
    let home = tempfile::tempdir().unwrap();
    let desk = Desk::at(home.path().into());
    let mut screen = watch(&desk, port);
    for (word, again) in [("faux", false), (PASSWORD, true)] {
        let (id, question) = screen.question().await;
        let Question::Password { refused, account, .. } = question else { panic!("{question:?}") };
        assert_eq!((refused, account), (again, format!("127.0.0.1:{port}")));
        screen.answer(id, typed(Secret::new(word)));
    }
    assert!(!screen.connected().await.encrypted);
    desk.sessions.send("v", vec![1]).unwrap();
    screen.until("image").await;
    desk.sessions.close("v");
    assert_eq!(screen.ended().await.0, Outcome::Closed);
}

#[tokio::test(flavor = "multi_thread")]
async fn un_mot_de_passe_en_clair_n_est_jamais_envoye_sans_bastion() {
    let port = server(|_, mut stream| {
        stream.write_all(&[1, 19]).unwrap();
        assert_eq!(read(&mut stream), [19]);
        stream.write_all(&[0, 2]).unwrap();
        assert_eq!(read(&mut stream), [0, 2]);
        stream.write_all(&[0, 1, 0, 0, 1, 0]).unwrap();
        // Rien d'autre ne doit arriver.
        assert_eq!(stream.read(&mut [0; 1]).unwrap_or(0), 0);
    });
    let home = tempfile::tempdir().unwrap();
    let (outcome, _, error, _) = watch(&Desk::at(home.path().into()), port).ended().await;
    assert_eq!(outcome, Outcome::Failed);
    assert!(error.unwrap().detail.unwrap().contains("256"));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "demande le conteneur de scripts/test-vnc.sh"]
async fn un_vrai_serveur_vnc() {
    let first: u16 = std::env::var("VORTEX_TEST_VNC").unwrap().parse().unwrap();
    // Mot de passe VNC, puis TLS avec mot de passe, puis TLS avec un compte.
    for (offset, tls) in [(0, false), (1, true), (2, true)] {
        let home = tempfile::tempdir().unwrap();
        let desk = Desk::at(home.path().into());
        let mut screen = watch(&desk, first + offset);
        if tls {
            let (id, question) = screen.question().await;
            assert!(matches!(question, Question::Certificate { .. }), "{question:?}");
            screen.answer(id, Answer::Trust);
        }
        let (mut id, mut question) = screen.question().await;
        if offset == 2 {
            assert!(matches!(question, Question::Username { .. }), "{question:?}");
            screen.answer(id, typed(Secret::new("vortex")));
            (id, question) = screen.question().await;
        }
        assert!(matches!(question, Question::Password { .. }), "{question:?}");
        screen.answer(id, typed(Secret::new(PASSWORD)));
        assert_eq!(screen.connected().await.encrypted, tls);
        // Écran partagé, puis lecture de son nom.
        desk.sessions.send("v", vec![1]).unwrap();
        screen.until("essai-vortex").await;
        desk.sessions.close("v");
        screen.ended().await;
    }
}
