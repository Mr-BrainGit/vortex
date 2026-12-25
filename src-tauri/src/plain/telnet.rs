//! Protocole Telnet (RFC 854, 855, 1073 et 1091). Seules les options utiles à un terminal sont acceptées.
//! L'environnement de cette machine n'est jamais communiqué.

use crate::ssh::Size;

const SE: u8 = 240;
const BREAK: u8 = 243;
const SB: u8 = 250;
const WILL: u8 = 251;
const WONT: u8 = 252;
const DO: u8 = 253;
const DONT: u8 = 254;
const IAC: u8 = 255;

const BINARY: u8 = 0;
const ECHO: u8 = 1;
const SUPPRESS_GO_AHEAD: u8 = 3;
const TERMINAL_TYPE: u8 = 24;
const WINDOW_SIZE: u8 = 31;

/// Au-delà, une négociation n'a pas de sens : elle est ignorée.
const MAX_OPTION: usize = 512;

#[derive(Default, PartialEq, Clone, Copy)]
enum State {
    #[default]
    Text,
    Command,
    Option(u8),
    Sub,
    SubCommand,
    /// Un retour chariot attend la suite : NUL n'est pas affiché.
    Return,
}

/// Options actives : ici, ou chez le serveur.
#[derive(Default)]
struct Flags([bool; 32]);

impl Flags {
    /// `true` si la valeur change. Ne répondre qu'à un changement évite une négociation sans fin.
    fn set(&mut self, option: u8, value: bool) -> bool {
        match self.0.get_mut(usize::from(option)) {
            Some(slot) if *slot != value => {
                *slot = value;
                true
            }
            _ => false,
        }
    }

    fn get(&self, option: u8) -> bool {
        self.0.get(usize::from(option)).copied().unwrap_or(false)
    }
}

pub struct Telnet {
    state: State,
    sub: Vec<u8>,
    ours: Flags,
    theirs: Flags,
    size: Size,
}

impl Telnet {
    pub fn new(size: Size) -> Self {
        Self {
            state: State::default(),
            sub: Vec::new(),
            ours: Flags::default(),
            theirs: Flags::default(),
            size,
        }
    }

    /// Le serveur affiche lui-même ce qui est tapé. Sinon, c'est à Vortex de le faire.
    pub fn echoes(&self) -> bool {
        self.theirs.get(ECHO)
    }

    /// Texte à afficher et réponse à envoyer.
    pub fn receive(&mut self, bytes: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let mut text = Vec::with_capacity(bytes.len());
        let mut reply = Vec::new();
        for &byte in bytes {
            self.state = match self.state {
                State::Return if byte == 0 => State::Text,
                State::Text | State::Return => match byte {
                    IAC => State::Command,
                    b'\r' if !self.theirs.get(BINARY) => {
                        text.push(byte);
                        State::Return
                    }
                    _ => {
                        text.push(byte);
                        State::Text
                    }
                },
                State::Command => match byte {
                    IAC => {
                        text.push(IAC);
                        State::Text
                    }
                    WILL | WONT | DO | DONT => State::Option(byte),
                    SB => {
                        self.sub.clear();
                        State::Sub
                    }
                    _ => State::Text,
                },
                State::Option(command) => {
                    self.negotiate(command, byte, &mut reply);
                    State::Text
                }
                State::Sub if byte == IAC => State::SubCommand,
                State::Sub => {
                    self.keep(byte);
                    State::Sub
                }
                State::SubCommand => match byte {
                    IAC => {
                        self.keep(IAC);
                        State::Sub
                    }
                    SE => {
                        // SEND vaut 1, IS vaut 0.
                        if self.sub == [TERMINAL_TYPE, 1] && self.ours.get(TERMINAL_TYPE) {
                            reply.extend_from_slice(&[IAC, SB, TERMINAL_TYPE, 0]);
                            reply.extend_from_slice(b"XTERM-256COLOR");
                            reply.extend_from_slice(&[IAC, SE]);
                        }
                        State::Text
                    }
                    _ => State::Text,
                },
            };
        }
        (text, reply)
    }

    fn keep(&mut self, byte: u8) {
        if self.sub.len() < MAX_OPTION {
            self.sub.push(byte);
        }
    }

    fn negotiate(&mut self, command: u8, option: u8, reply: &mut Vec<u8>) {
        match command {
            DO if matches!(option, BINARY | SUPPRESS_GO_AHEAD | TERMINAL_TYPE | WINDOW_SIZE) => {
                if self.ours.set(option, true) {
                    reply.extend_from_slice(&[IAC, WILL, option]);
                    if option == WINDOW_SIZE {
                        reply.extend(self.window());
                    }
                }
            }
            DO => reply.extend_from_slice(&[IAC, WONT, option]),
            DONT => {
                if self.ours.set(option, false) {
                    reply.extend_from_slice(&[IAC, WONT, option]);
                }
            }
            WILL if matches!(option, BINARY | ECHO | SUPPRESS_GO_AHEAD) => {
                if self.theirs.set(option, true) {
                    reply.extend_from_slice(&[IAC, DO, option]);
                }
            }
            WILL => reply.extend_from_slice(&[IAC, DONT, option]),
            _ => {
                if self.theirs.set(option, false) {
                    reply.extend_from_slice(&[IAC, DONT, option]);
                }
            }
        }
    }

    fn window(&self) -> Vec<u8> {
        let mut message = vec![IAC, SB, WINDOW_SIZE];
        for byte in [self.size.columns.to_be_bytes(), self.size.rows.to_be_bytes()].concat() {
            message.push(byte);
            if byte == IAC {
                message.push(IAC);
            }
        }
        message.extend_from_slice(&[IAC, SE]);
        message
    }

    /// Vide si le serveur ne s'intéresse pas aux dimensions.
    pub fn resize(&mut self, size: Size) -> Vec<u8> {
        self.size = size;
        if self.ours.get(WINDOW_SIZE) { self.window() } else { Vec::new() }
    }

    pub fn send(&self, typed: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(typed.len() + 2);
        for &byte in typed {
            bytes.push(byte);
            match byte {
                IAC => bytes.push(IAC),
                // Un service qui n'affiche pas la saisie lit des lignes entières.
                b'\r' if !self.echoes() => bytes.push(b'\n'),
                b'\r' if !self.ours.get(BINARY) => bytes.push(0),
                _ => {}
            }
        }
        bytes
    }

    pub fn interrupt() -> [u8; 2] {
        [IAC, BREAK]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn telnet() -> Telnet {
        Telnet::new(Size { columns: 255, rows: 40 })
    }

    #[test]
    fn les_options_utiles_sont_acceptees_une_seule_fois() {
        let mut telnet = telnet();
        let asked = [IAC, DO, TERMINAL_TYPE, IAC, DO, WINDOW_SIZE, IAC, WILL, ECHO, b'o', b'k'];
        let (text, reply) = telnet.receive(&asked);
        assert_eq!(text, b"ok");
        let window = [IAC, SB, WINDOW_SIZE, 0, 255, 255, 0, 40, IAC, SE];
        let expected =
            [&[IAC, WILL, TERMINAL_TYPE, IAC, WILL, WINDOW_SIZE][..], &window, &[IAC, DO, ECHO]].concat();
        assert_eq!(reply, expected);
        assert!(telnet.echoes());
        assert!(telnet.receive(&asked).1.is_empty(), "une demande répétée ne relance rien");
    }

    #[test]
    fn l_environnement_et_les_options_inconnues_sont_refuses() {
        let (_, reply) = telnet().receive(&[IAC, DO, 39, IAC, WILL, 200, IAC, DO, 35]);
        assert_eq!(reply, [IAC, WONT, 39, IAC, DONT, 200, IAC, WONT, 35]);
    }

    #[test]
    fn le_type_de_terminal_n_est_donne_que_s_il_est_demande() {
        let mut telnet = telnet();
        let ask = [IAC, SB, TERMINAL_TYPE, 1, IAC, SE];
        assert!(telnet.receive(&ask).1.is_empty());
        telnet.receive(&[IAC, DO, TERMINAL_TYPE]);
        assert!(telnet.receive(&ask).1.windows(5).any(|part| part == b"XTERM"));
    }

    #[test]
    fn une_commande_coupee_entre_deux_paquets_est_comprise() {
        let mut telnet = telnet();
        assert_eq!(telnet.receive(b"a\xff").0, b"a");
        assert_eq!(telnet.receive(&[IAC, b'b', b'\r']).0, b"\xffb\r");
        assert_eq!(telnet.receive(b"\0c").0, b"c");
    }

    #[test]
    fn la_saisie_est_echappee() {
        let mut telnet = telnet();
        assert_eq!(telnet.send(b"a\r"), b"a\r\n");
        telnet.receive(&[IAC, WILL, ECHO]);
        assert_eq!(telnet.send(b"\xff\r"), b"\xff\xff\r\0");
    }

    #[test]
    fn un_serveur_hostile_ne_bloque_rien() {
        let sample = [IAC, SB, 24, 1, IAC, SE, IAC, DO, 31, b'\r', 0, IAC, WILL, 1, b'x'];
        crate::hostile::feed(&sample.map(char::from).iter().collect::<String>(), |text| {
            let bytes: Vec<u8> = text.chars().map(|c| u8::try_from(c).unwrap_or(IAC)).collect();
            let mut telnet = telnet();
            let (text, _) = telnet.receive(&bytes);
            assert!(text.len() <= bytes.len() && telnet.sub.len() <= MAX_OPTION);
        });
    }
}
