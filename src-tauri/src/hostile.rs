//! Entrées abîmées, pour vérifier qu'aucun lecteur de texte venu de l'extérieur ne plante. Le tirage est
//! toujours le même : un échec se reproduit.

const ROUNDS: usize = 4000;
const PIECES: [&str; 22] = [
    "",
    "\0",
    "\n",
    "\r\n",
    "\x1b[",
    "\x1b]133;B\x07",
    "=",
    ":",
    "%",
    "#",
    "\"",
    "/",
    "\\",
    "..",
    "é",
    "🔑",
    "\u{202e}",
    "\u{fffd}",
    "99999999999999999999",
    "-1",
    "[",
    "]",
];

struct Dice(u64);

impl Dice {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % (limit.max(1) as u64)).unwrap()
    }
}

/// Appelle `read` avec des variantes de `sample` : morceaux retirés, répétés ou remplacés.
pub fn feed(sample: &str, mut read: impl FnMut(&str)) {
    let mut dice = Dice(0x5eed_cafe_f00d_1234);
    let whole: Vec<char> = sample.chars().collect();
    for _ in 0..ROUNDS {
        let mut text = whole.clone();
        for _ in 0..=dice.below(6) {
            let from = dice.below(text.len() + 1);
            let to = (from + dice.below(12)).min(text.len());
            let piece: Vec<char> = match dice.below(3) {
                0 => vec![],
                1 => text[from..to].repeat(2),
                _ => PIECES[dice.below(PIECES.len())].chars().collect(),
            };
            text.splice(from..to, piece);
        }
        read(&text.into_iter().collect::<String>());
    }
}
