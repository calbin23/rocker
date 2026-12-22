//! Seven-card hand evaluation.
//!
//! Strengths are the usual 7462 equivalence classes, `1` (worst high card) to
//! `7462` (royal flush), so comparing two hands is comparing two `u16`s.
//!
//! Without a flush the strength depends only on the multiset of ranks. That
//! multiset is encoded as `sum(5^rank)`, which is additive over cards and unique
//! (at most four of a rank), and looked up through a perfect hash small enough to
//! stay in L2. PEXT-based evaluators are avoided on purpose: PEXT is microcoded
//! and very slow on AMD CPUs before Zen 3.

use crate::cards::{Card, NUM_COMBOS, WITH_CARD, combo_index};
use std::collections::HashMap;
use std::sync::LazyLock;

const POW5: [u32; 13] = {
    let mut t = [1u32; 13];
    let mut i = 1;
    while i < 13 {
        t[i] = t[i - 1] * 5;
        i += 1;
    }
    t
};

const BUCKET_BITS: u32 = 13;
const SLOT_BITS: u32 = 16;

pub struct Evaluator {
    /// Strength of the best flush among the ranks in a 13-bit mask (0 if fewer than five).
    flush: Box<[u16]>,
    /// Perfect hash from rank-multiset key to strength.
    displacement: Box<[u16]>,
    values: Box<[u16]>,
    slot_mul: u32,
}

static EVALUATOR: LazyLock<Evaluator> = LazyLock::new(Evaluator::build);

/// The shared evaluator. Fetch it once outside hot loops.
pub fn evaluator() -> &'static Evaluator {
    &EVALUATOR
}

#[inline(always)]
fn bucket_of(key: u32) -> usize {
    (key.wrapping_mul(0x9E37_79B1) >> (32 - BUCKET_BITS)) as usize
}

impl Evaluator {
    fn build() -> Self {
        // Enumerate every five-card class once to map raw scores to dense strengths.
        let mut scores = Vec::with_capacity(7462);
        for_each_multiset(5, &mut |counts| {
            scores.push(score_ranks(counts));
        });
        for mask in 0u16..8192 {
            if mask.count_ones() == 5 {
                scores.push(score_flush(mask));
            }
        }
        scores.sort_unstable();
        scores.dedup();
        assert_eq!(scores.len(), 7462);
        let dense: HashMap<u32, u16> = scores.iter().enumerate().map(|(i, &s)| (s, i as u16 + 1)).collect();

        let mut flush = vec![0u16; 8192].into_boxed_slice();
        for mask in 0u16..8192 {
            if mask.count_ones() >= 5 {
                flush[mask as usize] = dense[&score_flush(mask)];
            }
        }

        let mut entries = Vec::with_capacity(49205);
        for_each_multiset(7, &mut |counts| {
            let key: u32 = counts.iter().zip(POW5).map(|(&c, p)| c as u32 * p).sum();
            entries.push((key, dense[&score_ranks(counts)]));
        });
        let (displacement, values, slot_mul) = build_perfect_hash(&entries);
        Evaluator { flush, displacement, values, slot_mul }
    }

    #[inline(always)]
    fn lookup(&self, key: u32) -> u16 {
        let slot = (key.wrapping_mul(self.slot_mul) >> (32 - SLOT_BITS)) as u16;
        let d = self.displacement[bucket_of(key)];
        self.values[(slot ^ d) as usize]
    }

    /// Prepares the board-dependent part of an evaluation.
    pub fn board(&self, board: [Card; 5]) -> BoardEval<'_> {
        let mut key = 0;
        let mut suits = [0u16; 4];
        for c in board {
            key += POW5[c.rank() as usize];
            suits[c.suit() as usize] |= 1 << c.rank();
        }
        let flush_suit = suits.iter().position(|m| m.count_ones() >= 3).unwrap_or(4) as u8;
        let flush_mask = if flush_suit < 4 { suits[flush_suit as usize] } else { 0 };
        BoardEval { ev: self, key, flush_suit, flush_mask }
    }

    /// Strength of every combo on `board`; combos that use a board card get 0.
    pub fn eval_all(&self, board: [Card; 5], out: &mut [u16; NUM_COMBOS]) {
        let b = self.board(board);
        // Combos are ordered by their high card, then by their low card, and without a flush
        // only ranks matter. So the part for each high card is the start of one row per rank.
        let by_ranks = b.by_ranks();
        let mut at = 0;
        for (rank, values) in by_ranks.iter().enumerate() {
            let row: [u16; 52] = std::array::from_fn(|lo| values[lo >> 2]);
            for hi in 4 * rank..4 * rank + 4 {
                // Copying a fixed length is faster; what is too much gets overwritten next.
                match out.get_mut(at..at + 52) {
                    Some(part) => part.copy_from_slice(&row),
                    None => out[at..].copy_from_slice(&row[..hi]),
                }
                at += hi;
            }
        }
        b.for_each_flush(|combo, strength| out[combo] = strength);
        for c in board {
            WITH_CARD[c.0 as usize].iter().for_each(|&combo| out[combo as usize] = 0);
        }
    }
}

/// An evaluator specialised to one five-card board.
#[derive(Clone, Copy)]
pub struct BoardEval<'a> {
    ev: &'a Evaluator,
    key: u32,
    flush_suit: u8,
    flush_mask: u16,
}

impl BoardEval<'_> {
    #[inline(always)]
    fn suited_bits(&self, [a, b]: [u8; 2]) -> u16 {
        let bit = |c: u8| ((c & 3 == self.flush_suit) as u16) << (c >> 2);
        bit(a) | bit(b)
    }

    /// Strengths by the ranks of the two hole cards, `[high][low]`, for hands that do not make
    /// a flush. Impossible combinations get 0.
    pub fn by_ranks(&self) -> [[u16; 13]; 13] {
        let mut out = [[0u16; 13]; 13];
        let left: [u32; 13] = std::array::from_fn(|rank| 4 - self.key / POW5[rank] % 5);
        for hi in 0..13 {
            for lo in 0..=hi {
                if left[hi] > (hi == lo) as u32 && left[lo] > 0 {
                    out[hi][lo] = self.ev.lookup(self.key + POW5[hi] + POW5[lo]);
                }
            }
        }
        out
    }

    /// Calls `f(combo, strength)` for every hand that makes a flush, including hands that use
    /// cards of the board. A flush beats everything else that is possible on such a board
    /// except quads and full houses, which cannot coexist with a flush in seven cards.
    pub fn for_each_flush(&self, mut f: impl FnMut(usize, u16)) {
        if self.flush_suit >= 4 {
            return;
        }
        let suit = self.flush_suit;
        let strength = |extra: u16| self.ev.flush[(self.flush_mask | extra) as usize];
        let off_suit = || (0..52).map(Card).filter(|c| c.suit() != suit);
        for hi in 0..13 {
            for lo in 0..hi {
                f(combo_index(Card::new(hi, suit), Card::new(lo, suit)), strength(1 << hi | 1 << lo));
            }
        }
        if self.flush_mask.count_ones() >= 4 {
            for rank in 0..13 {
                let s = strength(1 << rank);
                off_suit().for_each(|b| f(combo_index(Card::new(rank, suit), b), s));
            }
        }
        if self.flush_mask.count_ones() == 5 {
            for a in off_suit() {
                off_suit().take_while(|b| b.0 < a.0).for_each(|b| f(combo_index(a, b), strength(0)));
            }
        }
    }

    /// Strength of a holding that does not collide with the board.
    #[inline]
    pub fn rank(&self, a: Card, b: Card) -> u16 {
        if self.flush_suit < 4 {
            let mask = self.flush_mask | self.suited_bits([a.0, b.0]);
            if mask.count_ones() >= 5 {
                return self.ev.flush[mask as usize];
            }
        }
        self.ev.lookup(self.key + POW5[a.rank() as usize] + POW5[b.rank() as usize])
    }
}

/// Human-readable category of a strength.
pub fn category(strength: u16) -> &'static str {
    match strength {
        0 => "invalid",
        1..=1277 => "high card",
        1278..=4137 => "pair",
        4138..=4995 => "two pair",
        4996..=5853 => "three of a kind",
        5854..=5863 => "straight",
        5864..=7140 => "flush",
        7141..=7296 => "full house",
        7297..=7452 => "four of a kind",
        _ => "straight flush",
    }
}

/// Calls `f` with the rank counts of every multiset of `n` ranks (at most four of each).
fn for_each_multiset(n: u8, f: &mut dyn FnMut(&[u8; 13])) {
    fn rec(rank: usize, left: u8, counts: &mut [u8; 13], f: &mut dyn FnMut(&[u8; 13])) {
        if rank == 13 {
            if left == 0 {
                f(counts);
            }
            return;
        }
        for c in 0..=left.min(4) {
            counts[rank] = c;
            rec(rank + 1, left - c, counts, f);
        }
        counts[rank] = 0;
    }
    rec(0, n, &mut [0; 13], f);
}

/// Highest straight in a rank mask, as the rank of its top card.
fn straight_high(mask: u16) -> Option<u32> {
    for high in (4..13).rev() {
        if mask >> (high - 4) & 0x1F == 0x1F {
            return Some(high);
        }
    }
    // The wheel: ace plays low.
    (mask & 0x100F == 0x100F).then_some(3)
}

/// Packs a category and up to five tie-break ranks into an ordered score.
fn pack(category: u32, ranks: &[u32]) -> u32 {
    let mut s = category;
    for i in 0..5 {
        s = s << 4 | ranks.get(i).map_or(0, |r| r + 1);
    }
    s
}

fn score_flush(mask: u16) -> u32 {
    if let Some(high) = straight_high(mask) {
        return pack(8, &[high]);
    }
    let top: Vec<u32> = (0..13).rev().filter(|r| mask >> r & 1 == 1).take(5).collect();
    pack(5, &top)
}

/// Best non-flush hand for the given rank counts.
fn score_ranks(counts: &[u8; 13]) -> u32 {
    let mask = (0..13).fold(0u16, |m, r| m | ((counts[r] > 0) as u16) << r);
    let with = |n: u8| (0..13u32).rev().filter(move |&r| counts[r as usize] >= n);
    let kickers = |used: &[u32], n: usize| -> Vec<u32> { with(1).filter(|r| !used.contains(r)).take(n).collect() };

    if let Some(q) = with(4).next() {
        return pack(7, &[&[q], &kickers(&[q], 1)[..]].concat());
    }
    let trips = with(3).next();
    if let Some(t) = trips
        && let Some(p) = with(2).find(|&r| r != t)
    {
        return pack(6, &[t, p]);
    }
    if let Some(high) = straight_high(mask) {
        return pack(4, &[high]);
    }
    if let Some(t) = trips {
        return pack(3, &[&[t], &kickers(&[t], 2)[..]].concat());
    }
    let pairs: Vec<u32> = with(2).take(2).collect();
    match pairs[..] {
        [a, b] => pack(2, &[&[a, b], &kickers(&[a, b], 1)[..]].concat()),
        [a] => pack(1, &[&[a], &kickers(&[a], 3)[..]].concat()),
        _ => pack(0, &kickers(&[], 5)),
    }
}

/// Hash-and-displace: keys are split into buckets, and each bucket gets an XOR
/// displacement that sends all its keys to free slots.
fn build_perfect_hash(entries: &[(u32, u16)]) -> (Box<[u16]>, Box<[u16]>, u32) {
    let mut buckets: Vec<Vec<(u32, u16)>> = vec![Vec::new(); 1 << BUCKET_BITS];
    for &e in entries {
        buckets[bucket_of(e.0)].push(e);
    }
    let mut order: Vec<usize> = (0..buckets.len()).collect();
    order.sort_by_key(|&b| std::cmp::Reverse(buckets[b].len()));

    // The multiplier only has to be odd; retry with another one if a bucket cannot be placed.
    let mut slot_mul = 0x2545_F491u32;
    'retry: loop {
        slot_mul = slot_mul.wrapping_mul(0x6C07_8965) | 1;
        let slot = |key: u32| (key.wrapping_mul(slot_mul) >> (32 - SLOT_BITS)) as u16;
        let mut used = vec![false; 1 << SLOT_BITS];
        let mut values = vec![0u16; 1 << SLOT_BITS].into_boxed_slice();
        let mut displacement = vec![0u16; 1 << BUCKET_BITS].into_boxed_slice();
        for &b in &order {
            let keys = &buckets[b];
            let fits = |d: u16| {
                keys.iter().enumerate().all(|(i, &(k, _))| {
                    !used[(slot(k) ^ d) as usize] && keys[..i].iter().all(|&(k2, _)| slot(k2) != slot(k))
                })
            };
            let Some(d) = (0..=u16::MAX).find(|&d| fits(d)) else { continue 'retry };
            displacement[b] = d;
            for &(k, v) in keys {
                used[(slot(k) ^ d) as usize] = true;
                values[(slot(k) ^ d) as usize] = v;
            }
        }
        return (displacement, values, slot_mul);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::{COMBO_MASKS, COMBOS, cards_mask, parse_cards};
    use rayon::prelude::*;

    /// Slow, obviously correct evaluation: best of all 21 five-card subsets.
    fn reference(cards: &[Card; 7]) -> u32 {
        let mut best = 0;
        for skip_a in 0..7 {
            for skip_b in skip_a + 1..7 {
                let five: Vec<Card> = (0..7).filter(|&i| i != skip_a && i != skip_b).map(|i| cards[i]).collect();
                let mut counts = [0u8; 13];
                let mut mask = 0u16;
                for c in &five {
                    counts[c.rank() as usize] += 1;
                    mask |= 1 << c.rank();
                }
                let suited = five.iter().all(|c| c.suit() == five[0].suit());
                best = best.max(if suited { score_flush(mask) } else { score_ranks(&counts) });
            }
        }
        best
    }

    #[test]
    fn matches_reference_ordering() {
        let ev = evaluator();
        let mut rng = 0x1234_5678_9ABC_DEFFu64;
        let mut seen: HashMap<u32, u16> = HashMap::new();
        for _ in 0..60_000 {
            let mut cards = Vec::new();
            let mut used = 0u64;
            while cards.len() < 7 {
                rng ^= rng << 13;
                rng ^= rng >> 7;
                rng ^= rng << 17;
                let c = Card((rng >> 32) as u8 % 52);
                if used & c.mask() == 0 {
                    used |= c.mask();
                    cards.push(c);
                }
            }
            let cards: [Card; 7] = cards.try_into().unwrap();
            let got = ev.board(cards[..5].try_into().unwrap()).rank(cards[5], cards[6]);
            // Equal scores must map to equal strengths, checked against everything seen so far.
            assert_eq!(*seen.entry(reference(&cards)).or_insert(got), got, "{cards:?}");
        }
        let mut pairs: Vec<_> = seen.into_iter().collect();
        pairs.sort_unstable();
        assert!(pairs.windows(2).all(|w| w[0].1 < w[1].1), "ordering differs from the reference");
    }

    /// Category frequencies over all 133,784,560 seven-card hands are known exactly.
    #[test]
    fn exhaustive_category_counts() {
        let ev = evaluator();
        let totals = (0..52u8)
            .into_par_iter()
            .map(|a| {
                let mut hist = vec![0u64; 7463];
                let mut out = [0u16; NUM_COMBOS];
                for b in a + 1..52 {
                    for c in b + 1..52 {
                        for d in c + 1..52 {
                            for e in d + 1..52 {
                                ev.eval_all([Card(a), Card(b), Card(c), Card(d), Card(e)], &mut out);
                                for &v in &out {
                                    hist[v as usize] += 1;
                                }
                            }
                        }
                    }
                }
                hist
            })
            .reduce(|| vec![0; 7463], |a, b| a.iter().zip(&b).map(|(x, y)| x + y).collect());
        let mut by_category: HashMap<&str, u64> = HashMap::new();
        for (v, &n) in totals.iter().enumerate().skip(1) {
            *by_category.entry(category(v as u16)).or_default() += n;
        }
        // Every seven-card set is visited once per way of choosing its two "hole" cards.
        let expect = [
            ("straight flush", 41_584u64),
            ("four of a kind", 224_848),
            ("full house", 3_473_184),
            ("flush", 4_047_644),
            ("straight", 6_180_020),
            ("three of a kind", 6_461_620),
            ("two pair", 31_433_400),
            ("pair", 58_627_800),
            ("high card", 23_294_460),
        ];
        for (name, n) in expect {
            assert_eq!(by_category[name], n * 21, "{name}");
        }
    }

    #[test]
    fn batch_and_single_agree() {
        let ev = evaluator();
        let mut out = [0u16; NUM_COMBOS];
        for text in ["2c3c4c5c6c", "AsKsQsJs2d", "7h7d7s2c2d", "9h8h7hAcAd", "2c7d9hJsKc"] {
            let cards = parse_cards(text).unwrap();
            let board: [Card; 5] = cards[..].try_into().unwrap();
            ev.eval_all(board, &mut out);
            let single = ev.board(board);
            for (i, &[a, b]) in COMBOS.iter().enumerate() {
                if COMBO_MASKS[i] & cards_mask(&cards) != 0 {
                    assert_eq!(out[i], 0);
                } else {
                    assert_eq!(out[i], single.rank(Card(a), Card(b)));
                }
            }
        }
    }
}
