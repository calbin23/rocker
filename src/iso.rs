//! Suit isomorphism: canonical boards and their dense indices.
//!
//! Boards are treated as unordered sets, so a turn board has one index no matter
//! which of its cards came on the flop.

use crate::cards::{Card, SUIT_PERMS};

/// Maps a packed permutation code to its index in `SUIT_PERMS`.
static PERM_INDEX: [u8; 256] = {
    let mut t = [0u8; 256];
    let mut i = 0;
    while i < 24 {
        let p = SUIT_PERMS[i];
        t[(p[0] | p[1] << 2 | p[2] << 4 | p[3] << 6) as usize] = i as u8;
        i += 1;
    }
    t
};

/// Returns the canonical key of a set of cards and the suit permutation (index into
/// `SUIT_PERMS`) that maps the actual cards onto the canonical ones.
#[inline]
pub fn canonicalize(cards: &[Card]) -> (u64, usize) {
    let mut masks = [0u64; 4];
    for c in cards {
        masks[c.suit() as usize] |= 1 << c.rank();
    }
    // Rank suits by their rank mask, descending; ties are broken by suit so the result is
    // deterministic (tied suits are interchangeable anyway).
    let mut code = 0;
    let mut key = 0;
    for s in 0..4 {
        let place = (0..4).filter(|&o| masks[o] > masks[s] || (masks[o] == masks[s] && o < s)).count();
        code |= place << (2 * s);
        key |= masks[s] << (13 * (3 - place));
    }
    (key, PERM_INDEX[code] as usize)
}

fn key_to_cards(key: u64) -> Vec<Card> {
    let mut cards = Vec::new();
    for suit in 0..4u8 {
        let mask = key >> (13 * (3 - suit)) & 0x1FFF;
        cards.extend((0..13u8).filter(|r| mask >> r & 1 == 1).map(|r| Card::new(r, suit)));
    }
    cards
}

/// Dense numbering of all canonical boards of a given size.
pub struct BoardIndex {
    boards: Vec<Vec<Card>>,
    /// How many concrete boards each canonical one stands for.
    weights: Vec<u32>,
    table: Vec<(u64, u32)>,
    shift: u32,
}

impl BoardIndex {
    pub fn new(num_cards: usize) -> Self {
        assert!((3..=5).contains(&num_cards));
        let mut keys = Vec::new();
        let mut cards = Vec::with_capacity(num_cards);
        fn rec(first: u8, left: usize, cards: &mut Vec<Card>, keys: &mut Vec<u64>) {
            if left == 0 {
                keys.push(canonicalize(cards).0);
                return;
            }
            for c in first..52 {
                cards.push(Card(c));
                rec(c + 1, left - 1, cards, keys);
                cards.pop();
            }
        }
        rec(0, num_cards, &mut cards, &mut keys);
        keys.sort_unstable();

        let mut boards = Vec::new();
        let mut weights: Vec<u32> = Vec::new();
        let mut unique = Vec::new();
        for key in keys {
            if unique.last() == Some(&key) {
                *weights.last_mut().unwrap() += 1;
            } else {
                unique.push(key);
                boards.push(key_to_cards(key));
                weights.push(1);
            }
        }

        let bits = (unique.len() * 2).next_power_of_two().trailing_zeros();
        let mut index = BoardIndex { boards, weights, table: vec![(u64::MAX, 0); 1 << bits], shift: 64 - bits };
        for (id, key) in unique.into_iter().enumerate() {
            let mut slot = index.slot(key);
            while index.table[slot].0 != u64::MAX {
                slot = (slot + 1) & (index.table.len() - 1);
            }
            index.table[slot] = (key, id as u32);
        }
        index
    }

    #[inline(always)]
    fn slot(&self, key: u64) -> usize {
        (key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> self.shift) as usize
    }

    pub fn len(&self) -> usize {
        self.boards.len()
    }

    pub fn is_empty(&self) -> bool {
        self.boards.is_empty()
    }

    /// The canonical representative of board `id`.
    pub fn board(&self, id: usize) -> &[Card] {
        &self.boards[id]
    }

    pub fn weight(&self, id: usize) -> u32 {
        self.weights[id]
    }

    /// Index of the canonical board for `cards`, plus the suit permutation leading to it.
    #[inline]
    pub fn lookup(&self, cards: &[Card]) -> (usize, usize) {
        let (key, perm) = canonicalize(cards);
        let mut slot = self.slot(key);
        loop {
            let (k, id) = self.table[slot];
            if k == key {
                return (id as usize, perm);
            }
            debug_assert!(k != u64::MAX, "board size does not match this index");
            slot = (slot + 1) & (self.table.len() - 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::permute_card;

    #[test]
    fn canonical_board_counts_are_the_known_ones() {
        for (n, canonical, total) in [(3, 1755, 22_100u64), (4, 16_432, 270_725), (5, 134_459, 2_598_960)] {
            let index = BoardIndex::new(n);
            assert_eq!(index.len(), canonical);
            assert_eq!((0..index.len()).map(|i| index.weight(i) as u64).sum::<u64>(), total);
        }
    }

    #[test]
    fn lookup_maps_onto_the_representative() {
        let index = BoardIndex::new(4);
        let mut x = 99u64;
        for _ in 0..20_000 {
            let mut cards: Vec<Card> = Vec::new();
            while cards.len() < 4 {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let c = Card((x >> 33) as u8 % 52);
                if !cards.contains(&c) {
                    cards.push(c);
                }
            }
            let (id, perm) = index.lookup(&cards);
            let mut mapped: Vec<Card> = cards.iter().map(|&c| permute_card(c, perm)).collect();
            let mut expect = index.board(id).to_vec();
            mapped.sort();
            expect.sort();
            assert_eq!(mapped, expect);
        }
    }
}
