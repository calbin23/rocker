//! Payoffs of every terminal for every way the showdown can turn out.

use crate::betting::MAX_PLAYERS;
use crate::payoff::Payoffs;
use crate::tree::{NodeKind, Tree};
use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::RwLock;

/// Showdowns with up to this many players are tabulated in advance.
const TABULATED: usize = 3;
const SHARDS: usize = 64;
type Payoff = [f32; MAX_PLAYERS];

pub struct Outcomes {
    num_players: usize,
    /// First value of each terminal: `[ordering][player]`.
    starts: Vec<u32>,
    values: Vec<f32>,
    /// Larger showdowns, computed when first needed (there are too many orderings to list,
    /// and most never come up). Keyed by terminal and the players' ranks.
    large: Vec<RwLock<HashMap<(u32, u64), Payoff>>>,
}

/// Compact number of an ordering of up to three players' ranks, `None` if it is impossible.
/// Two players: loss, tie, win for the first. Three: the 13 weak orderings.
const fn number_triple(code: usize) -> Option<u8> {
    // `code` holds the comparisons (first, second), (first, third), (second, third), each
    // 0 = less, 1 = equal, 2 = greater.
    let mut number = 0;
    let mut c = 0;
    loop {
        let (ab, ac, bc) = (c / 9, c / 3 % 3, c % 3);
        // Given the first two comparisons with a, some results between b and c are impossible.
        let possible = match (ab, ac) {
            (1, _) => bc == ac,
            (_, 1) => bc == 2 - ab,
            (0, 2) => bc == 2,
            (2, 0) => bc == 0,
            _ => true,
        };
        if c == code {
            return if possible { Some(number) } else { None };
        }
        number += possible as u8;
        c += 1;
    }
}

static TRIPLES: [u8; 27] = {
    let mut t = [u8::MAX; 27];
    let mut c = 0;
    while c < 27 {
        if let Some(n) = number_triple(c) {
            t[c] = n;
        }
        c += 1;
    }
    t
};

const fn num_orderings(active: usize) -> usize {
    match active {
        1 => 1,
        2 => 3,
        3 => 13,
        _ => 0,
    }
}

#[inline(always)]
fn compare(a: u8, b: u8) -> usize {
    (1 + (a > b) as usize) - (a < b) as usize
}

impl Outcomes {
    pub fn new(tree: &Tree, payoffs: &Payoffs) -> Result<Outcomes, String> {
        let n = tree.rules.num_players;
        let active = |t: usize| n - tree.terminals[t].folded.count_ones() as usize;
        let mut starts = Vec::with_capacity(tree.terminals.len());
        let mut total = 0usize;
        for t in 0..tree.terminals.len() {
            starts.push(u32::try_from(total).map_err(|_| "the tree has too many showdowns")?);
            total += num_orderings(active(t)) * n;
        }
        // Give every task the part of the array that belongs to its terminals.
        let mut values = vec![0.0f32; total];
        let mut parts = Vec::new();
        let mut rest = &mut values[..];
        for t in 0..tree.terminals.len() {
            let (part, tail) = rest.split_at_mut(num_orderings(active(t)) * n);
            parts.push(part);
            rest = tail;
        }
        parts.into_par_iter().enumerate().for_each(|(t, part)| {
            let terminal = &tree.terminals[t];
            let mut seats = (0..n).filter(|&p| terminal.folded >> p & 1 == 0);
            let seats: [Option<usize>; TABULATED] = std::array::from_fn(|_| seats.next());
            let mut store = |ordering: usize, ranks: [u16; TABULATED]| {
                let mut strength = [0; MAX_PLAYERS];
                seats.iter().zip(ranks).filter_map(|(&seat, r)| Some((seat?, r))).for_each(|(seat, r)| strength[seat] = r);
                let v = payoffs.settle(terminal, &strength);
                part[ordering * n..][..n].iter_mut().zip(v).for_each(|(out, v)| *out = v as f32);
            };
            match active(t) {
                1 => store(0, [1, 0, 0]),
                2 => (0..3).for_each(|o| store(o, [o as u16, 1, 0])),
                3 => {
                    for code in 0..27usize {
                        // Any ranks consistent with the comparisons will do.
                        for ranks in 0..27u16 {
                            let r = [ranks / 9, ranks / 3 % 3, ranks % 3];
                            let c = |i: usize, j: usize| compare(r[i] as u8, r[j] as u8);
                            if c(0, 1) * 9 + c(0, 2) * 3 + c(1, 2) == code {
                                store(TRIPLES[code] as usize, r);
                                break;
                            }
                        }
                    }
                }
                _ => {}
            }
        });
        let large = (0..SHARDS).map(|_| RwLock::default()).collect();
        Ok(Outcomes { num_players: n, starts, values, large })
    }

    /// Largest amount won or lost at any fold or showdown of up to three players.
    pub fn largest(&self) -> f32 {
        self.values.iter().fold(0.0, |m, v| v.abs().max(m))
    }

    /// Payoffs of all players. `ranks` orders the hands of the players still in.
    #[inline]
    pub fn get(&self, tree: &Tree, payoffs: &Payoffs, terminal: usize, ranks: &[u8; MAX_PLAYERS]) -> Payoff {
        let t = &tree.terminals[terminal];
        let active = !t.folded & ((1 << self.num_players) - 1);
        let first = active.trailing_zeros() as usize;
        let ordering = match active.count_ones() {
            1 => 0,
            2 => compare(ranks[first], ranks[15 - active.leading_zeros() as usize]),
            3 => {
                let last = 15 - active.leading_zeros() as usize;
                let middle = (active & (active - 1)).trailing_zeros() as usize;
                let c = |i: usize, j: usize| compare(ranks[i], ranks[j]);
                TRIPLES[c(first, middle) * 9 + c(first, last) * 3 + c(middle, last)] as usize
            }
            _ => return self.get_large(tree, payoffs, terminal, ranks),
        };
        let at = self.starts[terminal] as usize + ordering * self.num_players;
        let mut out = [0.0; MAX_PLAYERS];
        out[..self.num_players].copy_from_slice(&self.values[at..at + self.num_players]);
        out
    }

    #[cold]
    fn get_large(&self, tree: &Tree, payoffs: &Payoffs, terminal: usize, ranks: &[u8; MAX_PLAYERS]) -> Payoff {
        let t = &tree.terminals[terminal];
        // Only the order matters, so equal orders share an entry.
        let mut strength = [0u16; MAX_PLAYERS];
        let active = |p: usize| t.folded >> p & 1 == 0;
        for p in (0..self.num_players).filter(|&p| active(p)) {
            let weaker = |&r: &u8| r < ranks[p];
            let mut seen = [false; 256];
            (0..self.num_players)
                .filter(|&q| active(q))
                .map(|q| ranks[q])
                .filter(weaker)
                .for_each(|r| seen[r as usize] = true);
            strength[p] = 1 + seen.iter().filter(|&&s| s).count() as u16;
        }
        let key = (terminal as u32, strength.iter().fold(0u64, |k, &s| k << 4 | s as u64));
        let hash = (key.1 ^ (key.0 as u64) << 32).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 58;
        let shard = &self.large[hash as usize % SHARDS];
        if let Some(v) = shard.read().unwrap().get(&key) {
            return *v;
        }
        let v = payoffs.settle(t, &strength).map(|x| x as f32);
        shard.write().unwrap().insert(key, v);
        v
    }
}

/// For every node, a terminal below it (itself for terminals). A player who has folded is
/// paid the same at each of them under chip EV.
pub fn some_terminal(tree: &Tree) -> Vec<u32> {
    let mut leaf = vec![0; tree.nodes.len()];
    // Children always come after their parent.
    for (i, node) in tree.nodes.iter().enumerate().rev() {
        leaf[i] = if node.kind == NodeKind::Decision { leaf[node.first_child as usize] } else { node.index };
    }
    leaf
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::betting::Rules;
    use crate::config::Config;

    fn compare_with_settlement(toml: &str, step: usize) {
        let rules = Rules::new(&Config::from_toml(toml).unwrap()).unwrap();
        let n = rules.num_players;
        let tree = Tree::build(&rules, 1 << 20).unwrap();
        let payoffs = Payoffs::new(&rules).unwrap();
        let outcomes = Outcomes::new(&tree, &payoffs).unwrap();
        let mut seen = [false; MAX_PLAYERS + 1];
        let mut rng = crate::rng::Rng::new(1, 1);
        for (t, terminal) in tree.terminals.iter().enumerate().step_by(step) {
            seen[n - terminal.folded.count_ones() as usize] = true;
            for _ in 0..60 {
                let ranks: [u8; MAX_PLAYERS] = std::array::from_fn(|p| if p < n { rng.below(4) as u8 } else { 0 });
                let direct = payoffs.settle(terminal, &ranks.map(u16::from));
                // Twice, to cover both computing and looking up.
                for _ in 0..2 {
                    let got = outcomes.get(&tree, &payoffs, t, &ranks);
                    for p in 0..n {
                        assert!((got[p] as f64 - direct[p]).abs() < 1e-5, "{terminal:?} {ranks:?} {got:?} {direct:?}");
                    }
                }
            }
        }
        assert!(seen[1..=n].iter().all(|&s| s), "{seen:?}");
    }

    #[test]
    fn agrees_with_direct_settlement() {
        compare_with_settlement(
            "[game]\nstacks = [6, 9, 12, 7]\nante = 0.1\n[icm]\npayouts = [50, 30, 20]\n\
             [preflop]\nopen = \"allin\"\nmax_flop_players = 2\nlimp = \"none\"",
            1,
        );
        compare_with_settlement(
            "[game]\nstacks = [6, 9, 12, 7, 8, 4, 5, 11, 10]\nante = 0.1\n\
             [preflop]\nopen = \"allin\"\nmax_flop_players = 2\nlimp = \"none\"",
            13,
        );
    }

    #[test]
    fn thirteen_orderings_of_three_players() {
        assert_eq!(TRIPLES.iter().filter(|&&t| t != u8::MAX).max(), Some(&12));
        assert_eq!(TRIPLES.iter().filter(|&&t| t != u8::MAX).count(), 13);
    }
}
