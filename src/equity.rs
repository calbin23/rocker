//! All-in equities between ranges.

use crate::abstraction::boards;
use crate::betting::{MAX_PLAYERS, RIVER};
use crate::cards::*;
use crate::eval::evaluator;
use crate::rng::Rng;
use crate::simd::{F8, LANES};
use rayon::prelude::*;
use std::sync::atomic::{AtomicU64, Ordering};

const ROW: usize = NUM_CLASSES.next_multiple_of(LANES);

/// Exact preflop all-in results between all pairs of starting-hand classes, summed over all
/// boards and all ways to deal the two hands.
pub struct PreflopMatrix {
    won: Vec<f64>,
    tied: Vec<f64>,
}

impl PreflopMatrix {
    /// Goes through all 2,598,960 boards (134,459 up to suit symmetry).
    pub fn new() -> PreflopMatrix {
        let index = boards(RIVER);
        const PARTS: usize = 64;
        struct Part {
            won: Vec<f64>,
            tied: Vec<f64>,
        }
        let parts: Vec<Part> = (0..PARTS)
            .into_par_iter()
            .map(|part| {
                let zero = || vec![0.0f64; NUM_CLASSES * ROW];
                let mut total = Part { won: zero(), tied: zero() };
                let mut strength = [0u16; NUM_COMBOS];
                let mut order: Vec<u32> = Vec::with_capacity(NUM_COMBOS);
                let mut won = vec![F8::zero(); NUM_CLASSES * ROW / LANES];
                let mut upto = won.clone();
                for id in (part..index.len()).step_by(PARTS) {
                    evaluator().eval_all(index.board(id).try_into().unwrap(), &mut strength);
                    order.clear();
                    order.extend((0..NUM_COMBOS).filter(|&c| strength[c] > 0).map(|c| (strength[c] as u32) << 16 | c as u32));
                    order.sort_unstable();
                    won.fill(F8::zero());
                    upto.fill(F8::zero());
                    // Number of hands added so far by class, in total and holding each card.
                    let mut all = [F8::zero(); ROW / LANES];
                    let mut with = [[F8::zero(); ROW / LANES]; NUM_CARDS];
                    let bump = |row: &mut [F8; ROW / LANES], class: usize| {
                        // SAFETY: `F8` is eight `f32`s and `class < ROW`.
                        unsafe { *row.as_mut_ptr().cast::<f32>().add(class) += 1.0 };
                    };
                    let mut start = 0;
                    while start < order.len() {
                        let level = order[start] >> 16;
                        let end = start + order[start..].iter().take_while(|&&k| k >> 16 == level).count();
                        let hands = || order[start..end].iter().map(|&k| k as u16 as usize);
                        for (pass, table) in [&mut won, &mut upto].into_iter().enumerate() {
                            if pass == 1 {
                                for h in hands() {
                                    let class = COMBO_CLASS[h] as usize;
                                    bump(&mut all, class);
                                    COMBOS[h].iter().for_each(|&c| bump(&mut with[c as usize], class));
                                }
                            }
                            for h in hands() {
                                let row = &mut table[COMBO_CLASS[h] as usize * ROW / LANES..][..ROW / LANES];
                                let [a, b] = COMBOS[h].map(|c| &with[c as usize]);
                                for i in 0..ROW / LANES {
                                    row[i] += all[i] - a[i] - b[i];
                                }
                            }
                        }
                        // The hand itself was subtracted twice but added once.
                        for h in hands() {
                            let class = COMBO_CLASS[h] as usize;
                            let row = &mut upto[class * ROW / LANES..][..ROW / LANES];
                            // SAFETY: as above.
                            unsafe { *row.as_mut_ptr().cast::<f32>().add(class) += 1.0 };
                        }
                        start = end;
                    }
                    let weight = index.weight(id) as f64;
                    for (i, (&w, &u)) in won.iter().zip(&upto).enumerate() {
                        let (w, u) = (w.to_array(), u.to_array());
                        for l in 0..LANES {
                            total.won[i * LANES + l] += weight * w[l] as f64;
                            total.tied[i * LANES + l] += weight * (u[l] - w[l]) as f64;
                        }
                    }
                }
                total
            })
            .collect();
        let sum = |f: &dyn Fn(&Part) -> &Vec<f64>| (0..NUM_CLASSES * ROW).map(|i| parts.iter().map(|p| f(p)[i]).sum()).collect();
        PreflopMatrix { won: sum(&|p| &p.won), tied: sum(&|p| &p.tied) }
    }

    /// Pairs of combos of the two classes that can be dealt together.
    pub fn pairs(&self, a: u8, b: u8) -> f64 {
        // Every pair of hands sees C(48, 5) boards.
        let at = |a: u8, b: u8| a as usize * ROW + b as usize;
        (self.won[at(a, b)] + self.won[at(b, a)] + self.tied[at(a, b)]) / 1_712_304.0
    }

    /// Chance of `a` to win and to tie against `b`.
    pub fn win_tie(&self, a: u8, b: u8) -> (f64, f64) {
        let boards = self.pairs(a, b) * 1_712_304.0;
        let at = a as usize * ROW + b as usize;
        (self.won[at] / boards, self.tied[at] / boards)
    }

    pub fn equity(&self, a: u8, b: u8) -> f64 {
        let (win, tie) = self.win_tie(a, b);
        win + tie / 2.0
    }
}

impl Default for PreflopMatrix {
    fn default() -> Self {
        Self::new()
    }
}

/// Share of the pot each range wins when all cards are dealt out from `board`.
#[derive(Clone, Debug)]
pub struct Equities {
    pub share: Vec<f64>,
    /// Standard errors; zero if every possibility was counted.
    pub error: Vec<f64>,
}

/// Equities of 2-9 ranges, by exhaustive counting for two specific hands or two ranges on the
/// flop or later, and from `samples` random deals otherwise.
pub fn range_equities(ranges: &[&[f32; NUM_COMBOS]], board: &[Card], samples: u64, seed: u64) -> Result<Equities, String> {
    let mask = cards_mask(board);
    let live: Vec<Vec<u16>> = ranges
        .iter()
        .map(|r| (0..NUM_COMBOS as u16).filter(|&c| r[c as usize] > 0.0 && COMBO_MASKS[c as usize] & mask == 0).collect())
        .collect();
    if live.iter().any(Vec::is_empty) {
        return Err("a range is empty on this board".into());
    }
    if ranges.len() == 2 && (board.len() >= 3 || live.iter().all(|l| l.len() == 1)) {
        return exhaustive([ranges[0], ranges[1]], &live, board);
    }
    let choose: Vec<Vec<f64>> = ranges
        .iter()
        .zip(&live)
        .map(|(r, l)| {
            let mut sum = 0.0;
            l.iter()
                .map(|&c| {
                    sum += r[c as usize] as f64;
                    sum
                })
                .collect()
        })
        .collect();
    const PARTS: u64 = 64;
    let attempts = AtomicU64::new(0);
    let n = ranges.len();
    let parts: Vec<(u64, Vec<f64>, Vec<f64>)> = (0..PARTS)
        .into_par_iter()
        .map(|part| {
            let mut rng = Rng::new(seed, part);
            let (mut count, mut sum, mut squares) = (0, vec![0.0; n], vec![0.0; n]);
            let mut hands = vec![0usize; n];
            let mut tries = 0;
            while count < samples / PARTS && tries < 1000 + 100 * samples / PARTS {
                tries += 1;
                let mut dead = mask;
                let ok = hands.iter_mut().zip(&choose).zip(&live).all(|((hand, sums), live)| {
                    let u = rng.uniform64() * sums.last().unwrap();
                    *hand = live[sums.partition_point(|&s| s <= u).min(live.len() - 1)] as usize;
                    let free = COMBO_MASKS[*hand] & dead == 0;
                    dead |= COMBO_MASKS[*hand];
                    free
                });
                if !ok {
                    continue;
                }
                let mut full = [Card(0); 5];
                full[..board.len()].copy_from_slice(board);
                for c in &mut full[board.len()..] {
                    *c = loop {
                        let c = Card(rng.below(NUM_CARDS) as u8);
                        if dead & c.mask() == 0 {
                            break c;
                        }
                    };
                    dead |= c.mask();
                }
                let eval = evaluator().board(full);
                let ranks: Vec<u16> = hands.iter().map(|&h| eval.rank(Card(COMBOS[h][0]), Card(COMBOS[h][1]))).collect();
                let best = *ranks.iter().max().unwrap();
                let share = 1.0 / ranks.iter().filter(|&&r| r == best).count() as f64;
                for (p, &r) in ranks.iter().enumerate().filter(|(_, r)| **r == best) {
                    debug_assert_eq!(r, best);
                    sum[p] += share;
                    squares[p] += share * share;
                }
                count += 1;
            }
            attempts.fetch_add(count, Ordering::Relaxed);
            (count, sum, squares)
        })
        .collect();
    let count = attempts.into_inner() as f64;
    if count == 0.0 {
        return Err("the ranges can hardly ever be dealt together".into());
    }
    let total = |f: &dyn Fn(&(u64, Vec<f64>, Vec<f64>)) -> f64| parts.iter().map(f).sum::<f64>() / count;
    let share: Vec<f64> = (0..n).map(|p| total(&|x| x.1[p])).collect();
    let error = (0..n).map(|p| ((total(&|x| x.2[p]) - share[p] * share[p]).max(0.0) / count).sqrt()).collect();
    Ok(Equities { share, error })
}

/// Share of the pot that each hand of each range wins when all cards are dealt out from `board`.
/// With two ranges only the board is random (and from the flop on every one is counted); with
/// more, the other hands are drawn at random as well, `samples` times. NaN for hands that are not
/// held, or that leave the others nothing to hold.
pub fn hand_equities(ranges: &[&[f32; NUM_COMBOS]], board: &[Card], samples: usize, seed: u64) -> Vec<Vec<f32>> {
    const PARTS: usize = 64;
    let players = ranges.len();
    let empty = || vec![[0.0f64; 2]; players * NUM_COMBOS];
    let mask = cards_mask(board);
    let complete = |rng: &mut Rng, mut dead: u64| {
        let mut full = [Card(0); 5];
        full[..board.len()].copy_from_slice(board);
        for c in &mut full[board.len()..] {
            *c = loop {
                let c = Card(rng.below(NUM_CARDS) as u8);
                if dead & c.mask() == 0 {
                    break c;
                }
            };
            dead |= c.mask();
        }
        full
    };
    let two_ranges = |part: usize, sums: &mut [[f64; 2]], all: &Option<Vec<Vec<Card>>>| {
        let mut strength = [0u16; NUM_COMBOS];
        let mut add = |full: [Card; 5]| {
            evaluator().eval_all(full, &mut strength);
            for (p, sums) in sums.chunks_exact_mut(NUM_COMBOS).enumerate() {
                against_range(ranges[p], ranges[1 - p], &strength, sums);
            }
        };
        match all {
            Some(all) => all.iter().skip(part).step_by(PARTS).for_each(|b| add(b[..].try_into().unwrap())),
            None => {
                let mut rng = Rng::new(seed, part as u64);
                (0..samples.div_ceil(PARTS)).for_each(|_| add(complete(&mut rng, mask)));
            }
        }
    };
    let pools: Vec<HandPool> = ranges.iter().map(|r| HandPool::new(r, mask)).collect();
    let many_ranges = |part: usize, sums: &mut [[f64; 2]]| {
        let mut strength = [0u16; NUM_COMBOS];
        let mut rng = Rng::new(seed, part as u64);
        for (p, sums) in sums.chunks_exact_mut(NUM_COMBOS).enumerate() {
            for _ in 0..samples.div_ceil(PARTS) {
                // The hands come first: every set of them leaves equally many boards.
                let others = pools.iter().enumerate().filter(|(q, _)| *q != p).map(|(_, pool)| pool);
                let Some((hands, used)) = draw_together(others, &mut rng) else { return };
                let full = complete(&mut rng, mask | used);
                evaluator().eval_all(full, &mut strength);
                let (mut best, mut tied) = (0, 0);
                for &h in &hands[..players - 1] {
                    match strength[h].cmp(&best) {
                        std::cmp::Ordering::Greater => (best, tied) = (strength[h], 1),
                        std::cmp::Ordering::Equal => tied += 1,
                        std::cmp::Ordering::Less => {}
                    }
                }
                for (c, sum) in sums.iter_mut().enumerate() {
                    // Hands that clash with the board have no strength.
                    if ranges[p][c] > 0.0 && strength[c] > 0 && COMBO_MASKS[c] & used == 0 {
                        let share = match strength[c].cmp(&best) {
                            std::cmp::Ordering::Greater => 1.0,
                            std::cmp::Ordering::Equal => 1.0 / (tied + 1) as f64,
                            std::cmp::Ordering::Less => 0.0,
                        };
                        *sum = [sum[0] + share, sum[1] + 1.0];
                    }
                }
            }
        }
    };
    let all = (players == 2 && board.len() >= 3).then(|| runouts(board));
    let sums = (0..PARTS)
        .into_par_iter()
        .map(|part| {
            let mut sums = empty();
            if players == 2 { two_ranges(part, &mut sums, &all) } else { many_ranges(part, &mut sums) }
            sums
        })
        .reduce(empty, |mut a, b| {
            a.iter_mut().zip(&b).for_each(|(a, b)| *a = [a[0] + b[0], a[1] + b[1]]);
            a
        });
    let share = |[won, total]: &[f64; 2]| if *total > 0.0 { (won / total) as f32 } else { f32::NAN };
    sums.chunks_exact(NUM_COMBOS).map(|row| row.iter().map(share).collect()).collect()
}

/// Adds what each hand wins against a range on a full board, and the weight of that range.
fn against_range(own: &[f32; NUM_COMBOS], other: &[f32; NUM_COMBOS], strength: &[u16; NUM_COMBOS], sums: &mut [[f64; 2]]) {
    let mut order: Vec<u32> =
        (0..NUM_COMBOS).filter(|&c| strength[c] > 0).map(|c| (strength[c] as u32) << 16 | c as u32).collect();
    order.sort_unstable();
    // Weight of the hands seen so far: all of them, and those with each card.
    let (mut all, mut with) = (0.0f64, [0.0f64; NUM_CARDS]);
    let compatible = |all: f64, with: &[f64; NUM_CARDS], c: usize| {
        let [a, b] = COMBOS[c].map(usize::from);
        all - with[a] - with[b]
    };
    let mut won = vec![0.0f64; order.len()];
    let mut start = 0;
    while start < order.len() {
        let end = start + order[start..].iter().take_while(|&&k| k >> 16 == order[start] >> 16).count();
        let hands = || order[start..end].iter().map(|&k| k as u16 as usize);
        hands().zip(&mut won[start..]).for_each(|(c, won)| *won = compatible(all, &with, c));
        for c in hands() {
            all += other[c] as f64;
            COMBOS[c].iter().for_each(|&card| with[card as usize] += other[c] as f64);
        }
        // The very same hand is subtracted once per card.
        hands().zip(&mut won[start..]).for_each(|(c, won)| *won = (*won + compatible(all, &with, c) + other[c] as f64) / 2.0);
        start = end;
    }
    for (&k, won) in order.iter().zip(won) {
        let c = k as u16 as usize;
        if own[c] > 0.0 {
            let total = compatible(all, &with, c) + other[c] as f64;
            // Less than that is what rounding leaves of nothing.
            if total > 1e-9 * all {
                sums[c] = [sums[c][0] + won, sums[c][1] + total];
            }
        }
    }
}

/// Random hands from a range.
struct HandPool {
    live: Vec<u16>,
    upto: Vec<f64>,
}

impl HandPool {
    fn new(range: &[f32; NUM_COMBOS], dead: u64) -> HandPool {
        let live: Vec<u16> =
            (0..NUM_COMBOS as u16).filter(|&c| range[c as usize] > 0.0 && COMBO_MASKS[c as usize] & dead == 0).collect();
        let mut sum = 0.0;
        let upto = live.iter().map(|&c| {
            sum += range[c as usize] as f64;
            sum
        });
        HandPool { upto: upto.collect(), live }
    }

    fn draw(&self, rng: &mut Rng) -> Option<usize> {
        let u = rng.uniform64() * self.upto.last()?;
        Some(self.live[self.upto.partition_point(|&s| s <= u).min(self.live.len() - 1)] as usize)
    }
}

/// Draws one hand from each pool, all over again until none clash. Returns them and their cards.
fn draw_together<'a>(pools: impl Iterator<Item = &'a HandPool> + Clone, rng: &mut Rng) -> Option<([usize; MAX_PLAYERS], u64)> {
    'retry: for _ in 0..100_000 {
        let (mut hands, mut used) = ([0; MAX_PLAYERS], 0);
        for (pool, hand) in pools.clone().zip(&mut hands) {
            *hand = pool.draw(rng)?;
            if COMBO_MASKS[*hand] & used != 0 {
                continue 'retry;
            }
            used |= COMBO_MASKS[*hand];
        }
        return Some((hands, used));
    }
    None
}

/// All ways to complete a board.
fn runouts(board: &[Card]) -> Vec<Vec<Card>> {
    let mask = cards_mask(board);
    let mut runouts = vec![board.to_vec()];
    while runouts[0].len() < 5 {
        runouts = runouts
            .iter()
            .flat_map(|b| {
                let from = b[board.len()..].last().map_or(0, |c| c.0 + 1);
                (from..52).map(Card).filter(|c| c.mask() & mask == 0).map(move |c| [&b[..], &[c]].concat())
            })
            .collect();
    }
    runouts
}

fn exhaustive(ranges: [&[f32; NUM_COMBOS]; 2], live: &[Vec<u16>], board: &[Card]) -> Result<Equities, String> {
    let sums: Vec<(f64, f64)> = runouts(board)
        .par_iter()
        .map_init(
            || Box::new([0u16; NUM_COMBOS]),
            |strength, full| {
                let dead = cards_mask(full);
                evaluator().eval_all(full[..].try_into().unwrap(), strength);
                let (mut won, mut total) = (0.0, 0.0);
                // Hands of the second player sorted by strength, with running weights.
                let possible = |c: &&u16| COMBO_MASKS[**c as usize] & dead == 0;
                let mut other: Vec<u16> = live[1].iter().filter(possible).copied().collect();
                other.sort_unstable_by_key(|&c| strength[c as usize]);
                for &h in live[0].iter().filter(possible) {
                    let weight = ranges[0][h as usize] as f64;
                    for &o in &other {
                        if COMBO_MASKS[h as usize] & COMBO_MASKS[o as usize] == 0 {
                            let w = weight * ranges[1][o as usize] as f64;
                            total += w;
                            won += match strength[h as usize].cmp(&strength[o as usize]) {
                                std::cmp::Ordering::Greater => w,
                                std::cmp::Ordering::Equal => w / 2.0,
                                std::cmp::Ordering::Less => 0.0,
                            };
                        }
                    }
                }
                (won, total)
            },
        )
        .collect();
    let (won, total) = sums.iter().fold((0.0, 0.0), |s, x| (s.0 + x.0, s.1 + x.1));
    if total == 0.0 {
        return Err("the two ranges cannot be dealt together on this board".into());
    }
    Ok(Equities { share: vec![won / total, 1.0 - won / total], error: vec![0.0; 2] })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::range::Range;

    #[test]
    fn preflop_matrix_matches_known_equities() {
        let m = PreflopMatrix::new();
        let class = |name: &str| {
            let r = Range::parse(name).unwrap();
            COMBO_CLASS[r.weights.iter().position(|&w| w > 0.0).unwrap()]
        };
        // Published exact values.
        assert!((m.equity(class("AA"), class("KK")) - 0.8195).abs() < 2e-4);
        assert!((m.equity(class("AKs"), class("QQ")) - 0.4605).abs() < 5e-4);
        assert!((m.equity(class("AA"), class("72o")) - 0.8822).abs() < 5e-4);
        assert_eq!(m.pairs(class("AA"), class("AA")), 6.0);
        assert_eq!(m.pairs(class("AKs"), class("AKs")), 12.0);
        assert_eq!(m.pairs(class("AA"), class("KK")), 36.0);
        assert_eq!(m.equity(class("AKo"), class("AKo")), 0.5);
        let total: f64 = (0..169).map(|a| (0..169).map(|b| m.pairs(a, b)).sum::<f64>()).sum();
        assert_eq!(total, 1326.0 * 1225.0);
    }

    #[test]
    fn counting_and_sampling_agree() {
        let r = |s: &str| Range::parse(s).unwrap();
        // AsKs against QcQd preflop, exact.
        let e = range_equities(&[&r("AsKs").weights, &r("QcQd").weights], &[], 0, 0).unwrap();
        assert!((e.share[0] - 0.4621).abs() < 1e-3, "{e:?}");
        let board = parse_cards("Ks9s4h").unwrap();
        let (a, b) = (r("AK,99,QsJs"), r("KQ,AsTs,88:0.5"));
        let exact = range_equities(&[&a.weights, &b.weights], &board, 0, 0).unwrap();
        // A third player with an irrelevant blocked-off hand forces sampling.
        let three = range_equities(&[&a.weights, &b.weights, &r("2c2d").weights], &board, 400_000, 1).unwrap();
        assert!((three.share.iter().sum::<f64>() - 1.0).abs() < 1e-9);
        assert!((exact.share[0] - three.share[0]).abs() < 0.08);
        assert!(three.error.iter().all(|&e| e > 0.0 && e < 0.002));
    }

    #[test]
    fn hand_equities_agree_with_range_equities() {
        let r = |s: &str| Range::parse(s).unwrap();
        let ranges = [r("AK,99,QsJs,76s:0.5"), r("KQ,AsTs,88:0.5,99"), r("AA,T9s,55")];
        let weights: Vec<&[f32; NUM_COMBOS]> = ranges.iter().map(|r| &*r.weights).collect();
        for (board, players) in [("Ks9s4h", 2), ("Ks9s4h2d", 2), ("Ks9s4h2d3c", 3), ("Ks9s4h", 3)] {
            let board = parse_cards(board).unwrap();
            let used = &weights[..players];
            let hands = hand_equities(used, &board, 60_000, 1);
            let whole = range_equities(used, &board, 400_000, 2).unwrap();
            for p in 0..players {
                // Average over the hands, each as likely as the other ranges leave it.
                fn ways(ranges: &[&[f32; NUM_COMBOS]], dead: u64) -> f64 {
                    let Some((first, rest)) = ranges.split_first() else { return 1.0 };
                    (0..NUM_COMBOS)
                        .filter(|&c| first[c] > 0.0 && COMBO_MASKS[c] & dead == 0)
                        .map(|c| first[c] as f64 * ways(rest, dead | COMBO_MASKS[c]))
                        .sum()
                }
                let others: Vec<_> = (0..players).filter(|&q| q != p).map(|q| used[q]).collect();
                let (mut sum, mut total) = (0.0, 0.0);
                for c in (0..NUM_COMBOS).filter(|&c| used[p][c] > 0.0 && COMBO_MASKS[c] & cards_mask(&board) == 0) {
                    let w = used[p][c] as f64 * ways(&others, COMBO_MASKS[c] | cards_mask(&board));
                    (sum, total) = (sum + w * hands[p][c] as f64, total + w);
                }
                let tolerance = if players == 2 { 1e-6 } else { 4e-3 };
                assert!((sum / total - whole.share[p]).abs() < tolerance, "{board:?} {p}: {} {whole:?}", sum / total);
            }
        }
        // Aces against a random hand before the flop.
        let e = hand_equities(&[&r("AA").weights, &Range::full().weights], &[], 20_000, 3);
        let aces = combo_index(Card(51), Card(50));
        assert!((e[0][aces] - 0.852).abs() < 0.01, "{}", e[0][aces]);
    }
}
