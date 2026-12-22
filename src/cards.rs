//! Cards, two-card combos, the 169 starting-hand classes and suit permutations.

use std::fmt;
use std::sync::LazyLock;

pub const NUM_CARDS: usize = 52;
/// Number of distinct two-card holdings.
pub const NUM_COMBOS: usize = 1326;
/// Number of strategically distinct preflop holdings.
pub const NUM_CLASSES: usize = 169;

const RANK_CHARS: &[u8; 13] = b"23456789TJQKA";
const SUIT_CHARS: &[u8; 4] = b"cdhs";

/// A card, encoded as `rank * 4 + suit` with rank 0 = deuce … 12 = ace.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Card(pub u8);

impl Card {
    #[inline(always)]
    pub const fn new(rank: u8, suit: u8) -> Self {
        Card(rank * 4 + suit)
    }
    #[inline(always)]
    pub const fn rank(self) -> u8 {
        self.0 >> 2
    }
    #[inline(always)]
    pub const fn suit(self) -> u8 {
        self.0 & 3
    }
    #[inline(always)]
    pub const fn mask(self) -> u64 {
        1u64 << self.0
    }

    pub fn parse(s: &str) -> Result<Card, String> {
        let b = s.as_bytes();
        if b.len() != 2 {
            return Err(format!("'{s}' is not a card (expected e.g. \"Ah\")"));
        }
        let rank = parse_rank(b[0]).ok_or_else(|| format!("'{s}': unknown rank"))?;
        let suit = SUIT_CHARS
            .iter()
            .position(|&c| c == b[1].to_ascii_lowercase())
            .ok_or_else(|| format!("'{s}': unknown suit"))?;
        Ok(Card::new(rank, suit as u8))
    }
}

impl fmt::Display for Card {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}{}", rank_char(self.rank()), SUIT_CHARS[self.suit() as usize] as char)
    }
}

impl fmt::Debug for Card {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{self}")
    }
}

pub fn rank_char(rank: u8) -> char {
    RANK_CHARS[rank as usize] as char
}

pub fn parse_rank(c: u8) -> Option<u8> {
    RANK_CHARS.iter().position(|&r| r == c.to_ascii_uppercase()).map(|p| p as u8)
}

/// Parses a card list such as `"Qs Jh 2h"` or `"QsJh2h"`, rejecting duplicates.
pub fn parse_cards(s: &str) -> Result<Vec<Card>, String> {
    let compact: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace() && *b != b',').collect();
    if !compact.len().is_multiple_of(2) {
        return Err(format!("'{s}': odd number of characters in a card list"));
    }
    let mut cards = Vec::new();
    let mut seen = 0u64;
    for pair in compact.chunks(2) {
        let text = std::str::from_utf8(pair).map_err(|_| format!("'{s}': not ASCII"))?;
        let card = Card::parse(text)?;
        if seen & card.mask() != 0 {
            return Err(format!("'{s}': duplicate card {card}"));
        }
        seen |= card.mask();
        cards.push(card);
    }
    Ok(cards)
}

pub fn cards_mask(cards: &[Card]) -> u64 {
    cards.iter().fold(0, |m, c| m | c.mask())
}

pub fn cards_to_string(cards: &[Card]) -> String {
    cards.iter().map(|c| c.to_string()).collect::<Vec<_>>().join(" ")
}

/// Index of the combo made of two distinct cards, in `0..1326`.
#[inline(always)]
pub const fn combo_index(a: Card, b: Card) -> usize {
    let (lo, hi) = if a.0 < b.0 { (a.0 as usize, b.0 as usize) } else { (b.0 as usize, a.0 as usize) };
    hi * (hi - 1) / 2 + lo
}

/// `COMBOS[i]` is `[low card, high card]` of combo `i`.
pub static COMBOS: [[u8; 2]; NUM_COMBOS] = build_combos();
/// Bit mask of the two cards of each combo.
pub static COMBO_MASKS: [u64; NUM_COMBOS] = build_combo_masks();
/// Starting-hand class (`0..169`) of each combo.
pub static COMBO_CLASS: [u8; NUM_COMBOS] = build_combo_classes();

/// The 51 combos that contain each card.
pub static WITH_CARD: [[u16; 51]; NUM_CARDS] = {
    let mut t = [[0u16; 51]; NUM_CARDS];
    let mut card = 0;
    while card < 52 {
        let mut i = 0;
        while i < 51 {
            let other = if i < card { i } else { i + 1 };
            t[card as usize][i as usize] = combo_index(Card(card), Card(other)) as u16;
            i += 1;
        }
        card += 1;
    }
    t
};

/// All combos ordered by class, and where each class starts in that list.
pub static BY_CLASS: [u16; NUM_COMBOS] = build_by_class().0;
pub static CLASS_STARTS: [u16; NUM_CLASSES + 1] = build_by_class().1;

const fn build_by_class() -> ([u16; NUM_COMBOS], [u16; NUM_CLASSES + 1]) {
    let classes = build_combo_classes();
    let mut starts = [0u16; NUM_CLASSES + 1];
    let mut list = [0u16; NUM_COMBOS];
    let (mut n, mut class) = (0, 0);
    while class < NUM_CLASSES {
        starts[class] = n as u16;
        let mut i = 0;
        while i < NUM_COMBOS {
            if classes[i] as usize == class {
                list[n] = i as u16;
                n += 1;
            }
            i += 1;
        }
        class += 1;
    }
    starts[NUM_CLASSES] = n as u16;
    (list, starts)
}

const fn build_combos() -> [[u8; 2]; NUM_COMBOS] {
    let mut t = [[0u8; 2]; NUM_COMBOS];
    let (mut hi, mut i) = (1, 0);
    while hi < 52 {
        let mut lo = 0;
        while lo < hi {
            t[i] = [lo, hi];
            i += 1;
            lo += 1;
        }
        hi += 1;
    }
    t
}

const fn build_combo_masks() -> [u64; NUM_COMBOS] {
    let combos = build_combos();
    let mut t = [0u64; NUM_COMBOS];
    let mut i = 0;
    while i < NUM_COMBOS {
        t[i] = (1u64 << combos[i][0]) | (1u64 << combos[i][1]);
        i += 1;
    }
    t
}

const fn build_combo_classes() -> [u8; NUM_COMBOS] {
    let combos = build_combos();
    let mut t = [0u8; NUM_COMBOS];
    let mut i = 0;
    while i < NUM_COMBOS {
        let (lo, hi) = (Card(combos[i][0]), Card(combos[i][1]));
        // Cards are ordered by rank first, so `hi` has the higher (or equal) rank.
        t[i] = class_index(hi.rank(), lo.rank(), lo.suit() == hi.suit());
        i += 1;
    }
    t
}

/// Class index: suited hands at `hi * 13 + lo`, offsuit at `lo * 13 + hi`, pairs on the diagonal.
pub const fn class_index(hi: u8, lo: u8, suited: bool) -> u8 {
    if suited { hi * 13 + lo } else { lo * 13 + hi }
}

/// Splits a class index into `(high rank, low rank, suited)`.
pub const fn class_ranks(class: u8) -> (u8, u8, bool) {
    let (row, col) = (class / 13, class % 13);
    if row > col { (row, col, true) } else { (col, row, false) }
}

/// Number of combos in a class: 6 for pairs, 4 suited, 12 offsuit.
pub const fn class_combos(class: u8) -> usize {
    let (hi, lo, suited) = class_ranks(class);
    if hi == lo {
        6
    } else if suited {
        4
    } else {
        12
    }
}

/// Conventional name of a class: `"AA"`, `"AKs"`, `"72o"`.
pub fn class_name(class: u8) -> String {
    let (hi, lo, suited) = class_ranks(class);
    let suffix = if hi == lo {
        ""
    } else if suited {
        "s"
    } else {
        "o"
    };
    format!("{}{}{}", rank_char(hi), rank_char(lo), suffix)
}

pub fn combo_name(combo: usize) -> String {
    let [lo, hi] = COMBOS[combo];
    format!("{}{}", Card(hi), Card(lo))
}

/// All 24 suit permutations; `SUIT_PERMS[p][s]` is the image of suit `s`. Entry 0 is the identity.
pub static SUIT_PERMS: [[u8; 4]; 24] = build_suit_perms();

const fn build_suit_perms() -> [[u8; 4]; 24] {
    let mut out = [[0u8; 4]; 24];
    let mut n = 0;
    let mut code = 0;
    while code < 256 {
        let p = [(code >> 6) as u8 & 3, (code >> 4) as u8 & 3, (code >> 2) as u8 & 3, code as u8 & 3];
        if p[0] != p[1] && p[0] != p[2] && p[0] != p[3] && p[1] != p[2] && p[1] != p[3] && p[2] != p[3] {
            out[n] = p;
            n += 1;
        }
        code += 1;
    }
    out
}

/// Index of a permutation within [`SUIT_PERMS`].
pub fn suit_perm_index(perm: [u8; 4]) -> usize {
    SUIT_PERMS.iter().position(|p| *p == perm).expect("not a suit permutation")
}

#[inline(always)]
pub fn permute_card(card: Card, perm: usize) -> Card {
    Card::new(card.rank(), SUIT_PERMS[perm][card.suit() as usize])
}

/// `COMBO_PERMS[p][c]` is the combo that `c` becomes under suit permutation `p`.
pub static COMBO_PERMS: LazyLock<Vec<[u16; NUM_COMBOS]>> = LazyLock::new(|| {
    (0..24)
        .map(|p| {
            let mut t = [0u16; NUM_COMBOS];
            for (i, &[a, b]) in COMBOS.iter().enumerate() {
                t[i] = combo_index(permute_card(Card(a), p), permute_card(Card(b), p)) as u16;
            }
            t
        })
        .collect()
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combo_indexing_round_trips() {
        for (i, &[a, b]) in COMBOS.iter().enumerate() {
            assert!(a < b);
            assert_eq!(combo_index(Card(a), Card(b)), i);
            assert_eq!(combo_index(Card(b), Card(a)), i);
        }
    }

    #[test]
    fn classes_partition_the_combos() {
        let mut count = [0usize; NUM_CLASSES];
        for &c in COMBO_CLASS.iter() {
            count[c as usize] += 1;
        }
        for (class, &n) in count.iter().enumerate() {
            assert_eq!(n, class_combos(class as u8), "{}", class_name(class as u8));
        }
        assert_eq!(class_name(COMBO_CLASS[combo_index(Card(51), Card(47))]), "AKs");
    }

    #[test]
    fn suit_permutations_are_bijections() {
        assert_eq!(SUIT_PERMS[0], [0, 1, 2, 3]);
        for p in COMBO_PERMS.iter() {
            let mut seen = vec![false; NUM_COMBOS];
            for &c in p.iter() {
                assert!(!std::mem::replace(&mut seen[c as usize], true));
            }
        }
    }

    #[test]
    fn parsing() {
        assert_eq!(cards_to_string(&parse_cards("Qs Jh2h").unwrap()), "Qs Jh 2h");
        assert!(parse_cards("QsQs").is_err());
        assert!(parse_cards("Qx").is_err());
        assert!(parse_cards("Q").is_err());
    }
}
