//! Clavier et souris. Un caractère part tel quel : il arrive juste, quelle que soit la disposition du serveur.
//! Un raccourci part comme une touche, à sa place sur la disposition que Vortex annonce.

use std::collections::HashMap;

use ironrdp::input::{Database, MouseButton, MousePosition, Operation, Scancode, WheelRotations};
use ironrdp::pdu::input::fast_path::FastPathInputEvent;

use super::layout::Layout;
use super::viewer::Gesture;

const NOTCH: i16 = 120;
/// AltGr et son équivalent sur Mac : ils ont déjà servi à composer le caractère.
const COMPOSERS: [u32; 2] = [0xfe03, 0xff7e];
#[derive(Default)]
pub struct Keys {
    state: Database,
    /// Ce qui a été envoyé pour chaque touche enfoncée : la même chose doit être relâchée.
    held: HashMap<u8, Sent>,
    buttons: u8,
    layout: Layout,
    /// Le serveur accepte les caractères.
    pub characters: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sent {
    Character(char),
    Key(Scancode),
}

fn character(symbol: u32) -> Option<char> {
    match symbol {
        0x20..=0x7e | 0xa0..=0xff => char::from_u32(symbol),
        // Pavé numérique.
        0xffaa..=0xffb9 => char::from_u32(symbol - 0xff80),
        0x20ac => Some('€'),
        0x13bc => Some('Œ'),
        0x13bd => Some('œ'),
        0x13be => Some('Ÿ'),
        0x0100_0100..=0x0110_ffff => char::from_u32(symbol - 0x0100_0000),
        _ => None,
    }
}

impl Keys {
    pub fn new(characters: bool, layout: Layout) -> Self {
        Self { characters, layout, ..Self::default() }
    }

    pub fn apply(&mut self, gesture: &Gesture) -> Vec<FastPathInputEvent> {
        match *gesture {
            Gesture::Key { symbol, position, down } => self.key(symbol, position, down),
            Gesture::Pointer { x, y, buttons } => self.pointer(x, y, buttons),
        }
    }

    /// Une touche restée enfoncée à la fermeture le resterait sur le serveur.
    pub fn release(&mut self) -> Vec<FastPathInputEvent> {
        self.held.clear();
        self.buttons = 0;
        self.state.release_all().to_vec()
    }

    fn key(&mut self, symbol: u32, position: u8, down: bool) -> Vec<FastPathInputEvent> {
        if COMPOSERS.contains(&symbol) {
            return Vec::new();
        }
        let sent = if down {
            let physical = Scancode::from_u8(position & 0x80 != 0, position & 0x7f);
            let sent = match character(symbol).filter(|_| self.characters) {
                Some(character) if self.shortcut() => {
                    Sent::Key(self.layout.position(character).unwrap_or(physical))
                }
                Some(character) => Sent::Character(character),
                None if position == 0 => return Vec::new(),
                None => Sent::Key(physical),
            };
            // Une répétition garde la forme du premier appui.
            *self.held.entry(position).or_insert(sent)
        } else {
            let Some(sent) = self.held.remove(&position) else { return Vec::new() };
            sent
        };
        let operation = match (sent, down) {
            (Sent::Character(character), true) => Operation::UnicodeKeyPressed(character),
            (Sent::Character(character), false) => Operation::UnicodeKeyReleased(character),
            (Sent::Key(code), true) => Operation::KeyPressed(code),
            (Sent::Key(code), false) => Operation::KeyReleased(code),
        };
        self.state.apply([operation]).to_vec()
    }

    /// Ctrl, Alt ou Windows est enfoncée.
    fn shortcut(&self) -> bool {
        [(false, 0x1d), (true, 0x1d), (false, 0x38), (true, 0x38), (true, 0x5b), (true, 0x5c)]
            .into_iter()
            .any(|(extended, code)| self.state.is_key_pressed(Scancode::from_u8(extended, code)))
    }

    fn pointer(&mut self, x: u16, y: u16, buttons: u8) -> Vec<FastPathInputEvent> {
        let mut operations = vec![Operation::MouseMove(MousePosition { x, y })];
        for (bit, button) in [(0, MouseButton::Left), (1, MouseButton::Middle), (2, MouseButton::Right)] {
            match (self.buttons >> bit & 1, buttons >> bit & 1) {
                (0, 1) => operations.push(Operation::MouseButtonPressed(button)),
                (1, 0) => operations.push(Operation::MouseButtonReleased(button)),
                _ => {}
            }
        }
        // Un cran de molette arrive comme l'appui d'un bouton.
        for (bit, is_vertical, rotation_units) in
            [(3, true, NOTCH), (4, true, -NOTCH), (5, false, -NOTCH), (6, false, NOTCH)]
        {
            if self.buttons >> bit & 1 == 0 && buttons >> bit & 1 == 1 {
                operations.push(Operation::WheelRotations(WheelRotations { is_vertical, rotation_units }));
            }
        }
        self.buttons = buttons;
        self.state.apply(operations).to_vec()
    }
}

#[cfg(test)]
mod tests {
    use ironrdp::pdu::input::fast_path::KeyboardFlags;

    use super::*;

    const RELEASE: KeyboardFlags = KeyboardFlags::RELEASE;
    const NONE: KeyboardFlags = KeyboardFlags::empty();

    #[test]
    fn un_caractere_part_tel_quel_et_un_raccourci_comme_une_touche() {
        let mut keys = Keys { characters: true, ..Keys::default() };
        // « é » d'un clavier français, sur la touche 2.
        assert_eq!(keys.key(0xe9, 0x03, true), [FastPathInputEvent::UnicodeKeyboardEvent(NONE, 0xe9)]);
        assert_eq!(keys.key(0xe9, 0x03, false), [FastPathInputEvent::UnicodeKeyboardEvent(RELEASE, 0xe9)]);
        // Ctrl+A : « a » est sur la touche Q d'un clavier français, mais sur A en américain.
        keys.key(0xffe3, 0x1d, true);
        assert_eq!(keys.key(0x61, 0x10, true), [FastPathInputEvent::KeyboardEvent(NONE, 0x1e)]);
        keys.key(0xffe3, 0x1d, false);
        // Relâchée après Ctrl, la touche reste celle qui a été envoyée.
        assert_eq!(keys.key(0x61, 0x10, false), [FastPathInputEvent::KeyboardEvent(RELEASE, 0x1e)]);
        // AltGr a déjà servi.
        assert!(keys.key(0xfe03, 0xb8, true).is_empty());
    }

    #[test]
    fn sans_caracteres_la_position_suffit() {
        let mut keys = Keys::default();
        assert_eq!(keys.key(0x61, 0x10, true), [FastPathInputEvent::KeyboardEvent(NONE, 0x10)]);
        let extended = FastPathInputEvent::KeyboardEvent(KeyboardFlags::EXTENDED, 0x48);
        assert_eq!(keys.key(0xff52, 0xc8, true), [extended]);
        assert_eq!(keys.release().len(), 2);
    }

    #[test]
    fn la_souris_garde_ses_boutons_et_sa_molette() {
        let mut keys = Keys::default();
        assert_eq!(keys.pointer(5, 6, 1).len(), 2);
        assert_eq!(keys.pointer(5, 6, 1).len(), 0);
        assert_eq!(keys.pointer(5, 6, 0).len(), 1);
        assert_eq!(keys.pointer(5, 6, 8).len(), 1);
        assert_eq!(keys.pointer(5, 6, 0).len(), 0);
    }
}
