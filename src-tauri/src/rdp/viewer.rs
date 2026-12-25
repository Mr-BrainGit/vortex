//! Face tournée vers l'interface. Elle parle le même langage que l'écran VNC (RFC 6143) : un seul panneau,
//! une seule façon de dessiner l'image et de lire le clavier et la souris, pour les deux protocoles.

use std::sync::Arc;

use ironrdp::graphics::pointer::DecodedPointer;
use ironrdp::pdu::geometry::InclusiveRectangle;
use ironrdp::session::image::DecodedImage;

use crate::error::AppError;

const RAW: i32 = 0;
const DESKTOP_SIZE: i32 = -223;
/// Touches décrites par leur position physique, que RDP demande.
const KEY_POSITIONS: i32 = -258;
const CURSOR: i32 = 0x574d_5664;
/// Au-delà, un seul rectangle englobant coûte moins cher à décrire.
const MAX_AREAS: usize = 16;
const PIXEL: usize = 4;

#[derive(Debug, PartialEq, Eq)]
pub enum Gesture {
    /// `position` : code de la touche sur un clavier PC, bit 7 pour les touches ajoutées.
    Key {
        symbol: u32,
        position: u8,
        down: bool,
    },
    Pointer {
        x: u16,
        y: u16,
        buttons: u8,
    },
}

/// Zone modifiée, bornes comprises.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Area {
    left: u16,
    top: u16,
    right: u16,
    bottom: u16,
}

impl Area {
    fn touches(self, other: Self) -> bool {
        self.left <= other.right
            && other.left <= self.right
            && self.top <= other.bottom
            && other.top <= self.bottom
    }

    fn with(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

#[derive(Default)]
pub struct Viewer {
    name: String,
    received: Vec<u8>,
    /// L'interface a demandé l'écran, puis reçu sa description.
    started: bool,
    greeted: bool,
    keys_announced: bool,
    /// L'interface a fini de dessiner et attend la suite.
    waiting: bool,
    resized: bool,
    cursor: Option<Cursor>,
    areas: Vec<Area>,
}

enum Cursor {
    Hidden,
    /// Aucune image : l'interface montre sa flèche.
    Default,
    Image(Arc<DecodedPointer>),
}

/// Longueur du premier message de `bytes`, une fois connue.
fn length(bytes: &[u8]) -> Result<Option<usize>, AppError> {
    let number = |at: usize, size: usize| {
        let part = bytes.get(at..at + size)?;
        Some(part.iter().fold(0, |total, &byte| total << 8 | usize::from(byte)))
    };
    let known = match bytes.first() {
        None => None,
        Some(0) => Some(20),
        Some(2) => number(2, 2).map(|count| 4 + 4 * count),
        Some(3) => Some(10),
        Some(4) => Some(8),
        Some(5) => Some(6),
        Some(255) => Some(12),
        // Le texte copié ne passe pas par ici.
        Some(_) => return Err(AppError::invalid("L'écran distant a reçu une commande inconnue.")),
    };
    Ok(known.filter(|&size| bytes.len() >= size))
}

impl Viewer {
    pub fn new(name: &str) -> Self {
        Self { name: name.to_owned(), ..Self::default() }
    }

    /// Octets venus de l'interface. Rend les gestes de l'utilisateur.
    pub fn receive(&mut self, bytes: &[u8]) -> Result<Vec<Gesture>, AppError> {
        self.received.extend_from_slice(bytes);
        let mut gestures = Vec::new();
        let mut at = 0;
        if !self.started && !self.received.is_empty() {
            self.started = true;
            at = 1;
        }
        while let Some(size) = length(&self.received[at..])? {
            let message = &self.received[at..at + size];
            let pair = |at: usize| u16::from_be_bytes([message[at], message[at + 1]]);
            match message[0] {
                3 => {
                    self.waiting = true;
                    // Une demande complète, et non les seuls changements.
                    if message[1] == 0 {
                        self.areas = vec![EVERYTHING];
                    }
                }
                5 => gestures.push(Gesture::Pointer { buttons: message[1], x: pair(2), y: pair(4) }),
                255 if message[1] == 0 => gestures.push(Gesture::Key {
                    down: pair(2) != 0,
                    symbol: u32::from(pair(4)) << 16 | u32::from(pair(6)),
                    position: message[11],
                }),
                _ => {}
            }
            at += size;
        }
        self.received.drain(..at);
        Ok(gestures)
    }

    pub fn changed(&mut self, area: &InclusiveRectangle) {
        let mut area = Area { left: area.left, top: area.top, right: area.right, bottom: area.bottom };
        while let Some(found) = self.areas.iter().position(|other| other.touches(area)) {
            area = area.with(self.areas.swap_remove(found));
        }
        self.areas.push(area);
        if self.areas.len() > MAX_AREAS {
            let all = self.areas.drain(..).reduce(Area::with);
            self.areas.extend(all);
        }
    }

    pub fn resized(&mut self) {
        self.resized = true;
        self.areas = vec![EVERYTHING];
    }

    pub fn cursor(&mut self, image: Arc<DecodedPointer>) {
        self.cursor = Some(Cursor::Image(image));
    }

    pub fn hide_cursor(&mut self) {
        self.cursor = Some(Cursor::Hidden);
    }

    pub fn default_cursor(&mut self) {
        self.cursor = Some(Cursor::Default);
    }

    /// Ce qu'il faut envoyer à l'interface, si elle est prête à le recevoir.
    pub fn update(&mut self, image: &DecodedImage) -> Option<Vec<u8>> {
        if !self.started {
            return None;
        }
        let (width, height) = (image.width(), image.height());
        if !self.greeted {
            self.greeted = true;
            self.resized = false;
            let mut hello = Vec::new();
            hello.extend(width.to_be_bytes());
            hello.extend(height.to_be_bytes());
            // 32 bits par point : rouge, vert, bleu, puis un octet perdu. noVNC redemande cette même forme.
            hello.extend([32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16, 0, 0, 0]);
            hello.extend(u32::try_from(self.name.len()).unwrap_or(0).to_be_bytes());
            hello.extend(self.name.as_bytes());
            return Some(hello);
        }
        let nothing = self.areas.is_empty() && self.cursor.is_none() && !self.resized;
        if !self.waiting || (nothing && self.keys_announced) {
            return None;
        }
        self.waiting = false;
        let mut count = 0_u16;
        let mut bytes = vec![0; 4];
        let mut header = |bytes: &mut Vec<u8>, [x, y, w, h]: [u16; 4], kind: i32| {
            count += 1;
            for value in [x, y, w, h] {
                bytes.extend(value.to_be_bytes());
            }
            bytes.extend(kind.to_be_bytes());
        };
        if !std::mem::replace(&mut self.keys_announced, true) {
            header(&mut bytes, [0; 4], KEY_POSITIONS);
        }
        if std::mem::take(&mut self.resized) {
            header(&mut bytes, [0, 0, width, height], DESKTOP_SIZE);
        }
        match self.cursor.take() {
            Some(Cursor::Image(cursor)) => {
                let place = [cursor.hotspot_x, cursor.hotspot_y, cursor.width, cursor.height];
                header(&mut bytes, place, CURSOR);
                bytes.extend([1, 0]);
                bytes.extend(&cursor.bitmap_data);
            }
            Some(Cursor::Hidden) => {
                header(&mut bytes, [0, 0, 1, 1], CURSOR);
                bytes.extend([1, 0, 0, 0, 0, 0]);
            }
            Some(Cursor::Default) => {
                let (w, h, pixels) = arrow();
                header(&mut bytes, [0, 0, w, h], CURSOR);
                bytes.extend([1, 0]);
                bytes.extend(pixels);
            }
            None => {}
        }
        for area in self.areas.drain(..) {
            let (right, bottom) = (area.right.min(width - 1), area.bottom.min(height - 1));
            if area.left > right || area.top > bottom {
                continue;
            }
            let (w, h) = (right - area.left + 1, bottom - area.top + 1);
            header(&mut bytes, [area.left, area.top, w, h], RAW);
            let start = usize::from(area.left) * PIXEL;
            let rows = image.data().chunks_exact(image.stride()).skip(usize::from(area.top));
            for row in rows.take(usize::from(h)) {
                bytes.extend(&row[start..start + usize::from(w) * PIXEL]);
            }
        }
        bytes[2..4].copy_from_slice(&count.to_be_bytes());
        Some(bytes)
    }
}

const EVERYTHING: Area = Area { left: 0, top: 0, right: u16::MAX, bottom: u16::MAX };

/// Flèche dessinée ici : le serveur demande celle du système sans en donner l'image.
fn arrow() -> (u16, u16, Vec<u8>) {
    const SHAPE: [&[u8]; 16] = [
        b"#          ",
        b"##         ",
        b"#.#        ",
        b"#..#       ",
        b"#...#      ",
        b"#....#     ",
        b"#.....#    ",
        b"#......#   ",
        b"#.......#  ",
        b"#........# ",
        b"#.....#####",
        b"#..#..#    ",
        b"#.# #..#   ",
        b"##  #..#   ",
        b"#    #..#  ",
        b"      ##   ",
    ];
    let pixels = SHAPE.iter().flat_map(|row| row.iter()).flat_map(|point| match point {
        b'#' => [0, 0, 0, 255],
        b'.' => [255; 4],
        _ => [0; 4],
    });
    (11, 16, pixels.collect())
}

#[cfg(test)]
mod tests {
    use ironrdp::graphics::image_processing::PixelFormat;

    use super::*;

    fn area(left: u16, top: u16, right: u16, bottom: u16) -> InclusiveRectangle {
        InclusiveRectangle { left, top, right, bottom }
    }

    #[test]
    fn l_image_suit_les_demandes_de_l_interface() {
        let image = DecodedImage::new(PixelFormat::RgbA32, 8, 4);
        let mut viewer = Viewer::new("pc");
        assert!(viewer.update(&image).is_none());
        viewer.receive(&[1]).unwrap();
        let hello = viewer.update(&image).unwrap();
        assert_eq!((&hello[..4], &hello[20..]), (&[0, 8, 0, 4][..], &[0, 0, 0, 2, b'p', b'c'][..]));
        viewer.changed(&area(0, 0, 1, 1));
        assert!(viewer.update(&image).is_none());

        // Un message coupé en deux attend sa fin.
        assert!(viewer.receive(&[3, 0, 0, 0, 0]).unwrap().is_empty());
        assert!(viewer.update(&image).is_none());
        viewer.receive(&[0, 0, 8, 0, 4]).unwrap();
        let first = viewer.update(&image).unwrap();
        assert_eq!(first[..4], [0, 0, 0, 2]);
        assert_eq!(first.len(), 4 + 12 + 12 + 8 * 4 * 4);

        viewer.receive(&[3, 1, 0, 0, 0, 0, 0, 8, 0, 4]).unwrap();
        assert!(viewer.update(&image).is_none());
        viewer.changed(&area(2, 1, 3, 2));
        viewer.changed(&area(3, 2, 4, 3));
        let next = viewer.update(&image).unwrap();
        assert_eq!(next[..16], [0, 0, 0, 1, 0, 2, 0, 1, 0, 3, 0, 3, 0, 0, 0, 0]);
        assert_eq!(next.len(), 16 + 3 * 3 * 4);
    }

    #[test]
    fn le_clavier_et_la_souris_sont_lus() {
        let mut viewer = Viewer::new("pc");
        let mut bytes = vec![1, 5, 1, 1, 0, 0, 7];
        bytes.extend([255, 0, 0, 1, 0, 0, 0, 97, 0, 0, 0, 0x1e]);
        let gestures = viewer.receive(&bytes).unwrap();
        assert_eq!(
            gestures,
            [
                Gesture::Pointer { x: 256, y: 7, buttons: 1 },
                Gesture::Key { symbol: 97, position: 0x1e, down: true },
            ]
        );
        assert!(viewer.receive(&[99]).is_err());
    }

    #[test]
    fn trop_de_zones_n_en_font_plus_qu_une() {
        let mut viewer = Viewer::new("pc");
        for index in 0..=MAX_AREAS as u16 {
            viewer.changed(&area(index * 4, 0, index * 4 + 1, 1));
        }
        assert_eq!(viewer.areas, [Area { left: 0, top: 0, right: 65, bottom: 1 }]);
    }
}
