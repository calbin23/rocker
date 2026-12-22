//! Random deals and how hands are grouped into information sets on each street.

use crate::abstraction::{BLOCKED, BoardBuckets, Buckets, LocalBuckets};
use crate::simd::equal_lanes;
use crate::betting::{MAX_PLAYERS, PREFLOP};
use crate::cards::*;
use crate::eval::{BoardEval, evaluator};
use crate::rng::Rng;
use std::sync::Arc;

/// How the hands of a street share strategies.
#[derive(Clone)]
pub enum Grouping {
    /// The 169 starting-hand classes (preflop).
    Classes,
    /// Card abstraction, the same buckets for every board.
    Buckets(Arc<Buckets>),
    /// Card abstraction made for the runouts of the starting board.
    Local(Arc<LocalBuckets>),
    /// Every hand on every runout has its own strategy. `known` cards are fixed in advance.
    Hands { known: usize },
    /// Everything together, for streets on which nobody has a decision to make.
    Unused,
}

impl Grouping {
    /// Information sets per runout.
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        match self {
            Grouping::Classes => NUM_CLASSES,
            Grouping::Buckets(b) => b.len(),
            Grouping::Local(b) => b.len(),
            Grouping::Hands { .. } => NUM_COMBOS,
            Grouping::Unused => 1,
        }
    }

    /// Runouts that are kept apart.
    pub fn slices(&self, street: u8) -> usize {
        match self {
            Grouping::Hands { known } => NUM_CARDS.pow((street as usize + 2 - known) as u32),
            _ => 1,
        }
    }

    pub fn slice(&self, board: &[Card]) -> usize {
        match self {
            Grouping::Hands { known } => board[*known..].iter().fold(0, |s, c| s * NUM_CARDS + c.0 as usize),
            _ => 0,
        }
    }

    pub fn on<'a>(&'a self, board: &[Card]) -> Lookup<'a> {
        match self {
            Grouping::Classes => Lookup::Classes,
            Grouping::Buckets(b) => Lookup::Buckets(b.board(board)),
            Grouping::Local(b) => Lookup::Buckets(b.board(board)),
            Grouping::Hands { .. } => Lookup::Hands(cards_mask(board)),
            Grouping::Unused => Lookup::Unused,
        }
    }
}

/// Information set of each hand on one board.
#[derive(Clone, Copy)]
pub enum Lookup<'a> {
    Classes,
    Buckets(BoardBuckets<'a>),
    Hands(u64),
    Unused,
}

impl Lookup<'_> {
    /// Index of a combo within the board's slice; [`BLOCKED`] if it shares a card with it.
    #[inline(always)]
    pub fn get(&self, combo: usize) -> u16 {
        match self {
            Lookup::Classes => COMBO_CLASS[combo] as u16,
            Lookup::Buckets(b) => b.get(combo),
            Lookup::Hands(board) => {
                if COMBO_MASKS[combo] & board == 0 { combo as u16 } else { BLOCKED }
            }
            Lookup::Unused => 0,
        }
    }
}

/// Draws hole cards for one player.
enum HandSampler {
    /// Any two cards, equally likely.
    Uniform,
    /// Alias method over the combos of a range: keep `combo` with probability `keep`, else
    /// take `alias`.
    Weighted(Vec<(f32, u16, u16)>),
}

impl HandSampler {
    fn new(weights: &[f32; NUM_COMBOS], board: u64) -> Result<HandSampler, String> {
        let live: Vec<u16> =
            (0..NUM_COMBOS as u16).filter(|&c| weights[c as usize] > 0.0 && COMBO_MASKS[c as usize] & board == 0).collect();
        let possible = COMBO_MASKS.iter().filter(|&&m| m & board == 0).count();
        if live.len() == possible && live.iter().all(|&c| weights[c as usize] == weights[live[0] as usize]) {
            return Ok(HandSampler::Uniform);
        }
        if live.is_empty() {
            return Err("a range is empty on this board".into());
        }
        let mean = live.iter().map(|&c| weights[c as usize] as f64).sum::<f64>() / live.len() as f64;
        let mut entries: Vec<(f32, u16, u16)> = Vec::new();
        let (mut small, mut large) = (Vec::new(), Vec::new());
        for &c in &live {
            let share = weights[c as usize] as f64 / mean;
            if share < 1.0 { small.push((c, share)) } else { large.push((c, share)) }
        }
        while let Some((c, share)) = small.pop() {
            let Some((big, left)) = large.pop() else {
                entries.push((1.0, c, c)); // rounding leftovers
                continue;
            };
            entries.push((share as f32, c, big));
            let left = left - (1.0 - share);
            if left < 1.0 { small.push((big, left)) } else { large.push((big, left)) }
        }
        entries.extend(large.into_iter().map(|(c, _)| (1.0, c, c)));
        Ok(HandSampler::Weighted(entries))
    }
}

/// The random part of the game: starting board and ranges, and the grouping per street.
pub struct CardModel {
    pub num_players: usize,
    pub first_street: u8,
    /// Cards on the table at the start.
    pub board: Vec<Card>,
    /// Starting weight of every combo, zero if blocked by the board.
    pub ranges: Vec<Box<[f32; NUM_COMBOS]>>,
    samplers: Vec<HandSampler>,
    /// Indexed by street; streets before the first are unused.
    pub groupings: [Grouping; 4],
}

/// One complete board.
#[derive(Clone, Copy)]
pub struct Run {
    pub board: [Card; 5],
    pub mask: u64,
    pub eval: BoardEval<'static>,
}

impl Run {
    fn new(board: [Card; 5]) -> Run {
        Run { board, mask: cards_mask(&board), eval: evaluator().board(board) }
    }

    pub fn strength(&self, combo: u16) -> u16 {
        let [a, b] = COMBOS[combo as usize].map(Card);
        self.eval.rank(a, b)
    }
}

/// Cards for everyone. The first run is the board that is played on; the others are
/// alternative boards on which preflop all-ins are also evaluated.
pub struct Deal {
    pub hands: [u16; MAX_PLAYERS],
    pub runs: Vec<Run>,
}

impl Deal {
    pub fn new(runs: usize) -> Deal {
        let run = Run::new([0, 1, 2, 3, 4].map(Card));
        Deal { hands: [0; MAX_PLAYERS], runs: vec![run; runs.max(1)] }
    }

    /// Cards on the table on a street.
    pub fn board(&self, street: u8) -> &[Card] {
        &self.runs[0].board[..if street == PREFLOP { 0 } else { street as usize + 2 }]
    }
}

impl CardModel {
    pub fn new(
        num_players: usize,
        board: Vec<Card>,
        ranges: Vec<Box<[f32; NUM_COMBOS]>>,
        groupings: [Grouping; 4],
    ) -> Result<CardModel, String> {
        let mask = cards_mask(&board);
        let first_street = if board.is_empty() { PREFLOP } else { board.len() as u8 - 2 };
        let mut model = CardModel { num_players, first_street, board, ranges, samplers: Vec::new(), groupings };
        for r in &mut model.ranges {
            (0..NUM_COMBOS).filter(|&c| COMBO_MASKS[c] & mask != 0).for_each(|c| r[c] = 0.0);
            model.samplers.push(HandSampler::new(r, mask)?);
        }
        // Make sure the ranges can be dealt together at all before sampling with rejection.
        let mut rng = Rng::new(0, 0);
        let mut hands = [0; MAX_PLAYERS];
        if !(0..100_000).any(|_| model.try_hands(&mut rng, &mut hands).is_some()) {
            return Err("the ranges can hardly ever be dealt together on this board".into());
        }
        Ok(model)
    }

    /// The same game picked up later: more cards on the table and narrower ranges.
    pub fn resume(&self, board: Vec<Card>, ranges: Vec<Box<[f32; NUM_COMBOS]>>) -> Result<CardModel, String> {
        CardModel::new(self.num_players, board, ranges, self.groupings.clone())
    }

    /// Whether a player may hold any two cards, all equally likely.
    pub fn is_uniform(&self, player: usize) -> bool {
        matches!(self.samplers[player], HandSampler::Uniform)
    }

    /// Hole cards for the players with a range, or `None` if they clash.
    fn try_hands(&self, rng: &mut Rng, hands: &mut [u16; MAX_PLAYERS]) -> Option<u64> {
        let mut dead = cards_mask(&self.board);
        for (sampler, hand) in self.samplers.iter().zip(hands) {
            if let HandSampler::Weighted(entries) = sampler {
                let (keep, combo, alias) = entries[rng.below(entries.len())];
                let c = if keep >= 1.0 || rng.uniform() < keep { combo } else { alias };
                if COMBO_MASKS[c as usize] & dead != 0 {
                    return None;
                }
                dead |= COMBO_MASKS[c as usize];
                *hand = c;
            }
        }
        Some(dead)
    }

    pub fn deal(&self, rng: &mut Rng, deal: &mut Deal) {
        let mut dead = loop {
            if let Some(dead) = self.try_hands(rng, &mut deal.hands) {
                break dead;
            }
        };
        let mut draw = |dead: &mut u64| loop {
            let c = Card(rng.below(NUM_CARDS) as u8);
            if *dead & c.mask() == 0 {
                *dead |= c.mask();
                return c;
            }
        };
        for (sampler, hand) in self.samplers.iter().zip(&mut deal.hands) {
            if let HandSampler::Uniform = sampler {
                let (a, b) = (draw(&mut dead), draw(&mut dead));
                *hand = combo_index(a, b) as u16;
            }
        }
        let known = self.board.len();
        for run in &mut deal.runs {
            let mut taken = dead;
            let mut board = [Card(0); 5];
            board[..known].copy_from_slice(&self.board);
            board[known..].iter_mut().for_each(|c| *c = draw(&mut taken));
            *run = Run::new(board);
        }
    }
}

/// The hands one player may hold given everyone else's cards and the board.
///
/// Hands of the same starting class that are in the same information set on every street and
/// equally strong in the end are worth the same all the way, so they are merged into one item.
/// Only a fraction of a street's information sets occurs on any one board; the walk uses their
/// positions in `present` ("local groups") throughout.
///
/// Whether a hand is possible, or equal to another, is unpredictable for the processor. The
/// loops below therefore always write their results, and only the counters depend on the data.
pub struct Items {
    /// Hands that do not clash with the board, by class, and the item each belongs to.
    pub combos: Vec<u16>,
    pub item: Vec<u16>,
    /// Probability of each item for the current player; adds up to one.
    pub weight: Vec<f32>,
    /// Local group of each item, per street.
    pub groups: [Vec<u16>; 4],
    /// Strength of each item on the board that is played on.
    pub strength: Vec<u16>,
    /// Information sets that occur, per street.
    pub present: [Vec<u16>; 4],
    /// Cards that the current player cannot hold because others do.
    pub dead: u64,
    /// Turns range weights into probabilities.
    pub scale: f32,
    /// Number of hands in each item.
    size: Vec<f32>,
    /// Item of every combo that does not clash with the board.
    item_of: Box<[u16; NUM_COMBOS]>,
    /// First hand of each class in `combos`, and their number.
    class_start: [u16; NUM_CLASSES + 1],
    /// Local group of each hand, per street, and its strength.
    local: [Vec<u16>; 4],
    hand_strength: Vec<u16>,
    table: Box<[u16; NUM_COMBOS]>,
}

impl Default for Items {
    fn default() -> Self {
        Items {
            combos: Vec::new(),
            item: Vec::new(),
            weight: Vec::new(),
            groups: Default::default(),
            strength: Vec::new(),
            present: Default::default(),
            dead: 0,
            scale: 0.0,
            size: Vec::new(),
            item_of: Box::new([0; NUM_COMBOS]),
            class_start: [0; NUM_CLASSES + 1],
            local: Default::default(),
            hand_strength: Vec::new(),
            table: Box::new([0; NUM_COMBOS]),
        }
    }
}

/// Room behind the last hand so that whole vectors can be read.
const SLACK: usize = 16;

impl Items {
    pub fn len(&self) -> usize {
        self.strength.len()
    }

    /// Lists the hands possible on the board of a new deal.
    pub fn list(&mut self, model: &CardModel, deal: &Deal) {
        let first = model.first_street as usize;
        let lookups: [Lookup; 4] = std::array::from_fn(|s| {
            if s >= first { model.groupings[s].on(deal.board(s as u8)) } else { Lookup::Classes }
        });
        for lookup in &lookups {
            if let Lookup::Buckets(b) = lookup {
                b.prefetch();
            }
        }
        evaluator().eval_all(deal.runs[0].board, &mut self.table);
        self.list_live(deal.runs[0].mask);
        let hands = self.combos.len();
        self.hand_strength.clear();
        self.hand_strength.extend(self.combos.iter().map(|&c| self.table[c as usize]));
        self.hand_strength.resize(hands + SLACK, 0);

        let start = first.max(1);
        let mut all_merged = true;
        for s in start..4 {
            let (local, present) = (&mut self.local[s], &mut self.present[s]);
            local.clear();
            present.clear();
            match &lookups[s] {
                Lookup::Buckets(b) => {
                    local.extend(self.combos.iter().map(|&c| b.place(c as usize)));
                    present.extend_from_slice(b.present);
                }
                Lookup::Hands(_) => {
                    // Every hand has its own strategy, so none can be merged.
                    all_merged = false;
                    local.extend(0..hands as u16);
                    present.extend_from_slice(&self.combos);
                }
                // All in one group, by the zeros added below.
                Lookup::Unused => present.push(0),
                Lookup::Classes => unreachable!("starting-hand classes are for play before the flop"),
            }
            local.resize(hands + SLACK, 0);
        }
        match start {
            _ if !all_merged => self.keep_apart(start),
            1 => self.merge::<4>(),
            2 => self.merge::<3>(),
            _ => self.merge::<2>(),
        }
        self.present[0].clear();
        if first == 0 {
            // All starting hands count as present, which keeps their order.
            self.present[0].extend(0..NUM_CLASSES as u16);
        }
    }

    /// Lists the hands that do not clash with the board by class.
    fn list_live(&mut self, mask: u64) {
        let mut n = 0;
        self.combos.resize(NUM_COMBOS + 1, 0);
        let combos: &mut [u16; NUM_COMBOS + 1] = (&mut self.combos[..]).try_into().unwrap();
        for (class, start) in CLASS_STARTS.windows(2).zip(&mut self.class_start) {
            *start = n as u16;
            for &c in &BY_CLASS[class[0] as usize..class[1] as usize] {
                combos[n.min(NUM_COMBOS)] = c;
                n += (COMBO_MASKS[c as usize] & mask == 0) as usize;
            }
        }
        self.class_start[NUM_CLASSES] = n as u16;
        self.combos.truncate(n);
    }

    /// Merges equal hands of the same class. `N` is one more than the number of streets left:
    /// there are that many features to compare, the last being the strength.
    fn merge<const N: usize>(&mut self) {
        let start = 5 - N;
        let hands = self.combos.len();
        self.item.resize(hands, 0);
        self.strength.resize(hands + 1, 0);
        self.size.resize(hands + 1, 0.0);
        self.groups[0].resize(hands + 1, 0);
        self.groups.iter_mut().skip(start).for_each(|g| g.resize(hands + 1, 0));
        let features: [&[u16]; N] =
            std::array::from_fn(|i| if i + 1 < N { &self.local[start + i][..] } else { &self.hand_strength[..] });
        assert!(features.iter().all(|f| f.len() >= hands + SLACK));
        let mut items = 0;
        for (class, range) in self.class_start.windows(2).enumerate() {
            let (first, count) = (range[0] as usize, (range[1] - range[0]) as usize);
            // A class has at most twelve hands. Only they can be equal to each other.
            let mut numbers = [0u16; 16];
            let valid = (1u32 << (2 * count)) - 1;
            for j in 0..count {
                // SAFETY: `first + 16` is within the slack checked above.
                let same = unsafe { equal_lanes(features.map(|f| f.as_ptr().add(first)), j) } & valid;
                // A hand opens a new item unless an earlier one is just like it.
                let earliest = same.trailing_zeros() as usize / 2;
                numbers[j] = items as u16;
                let item = numbers[earliest % 16];
                self.strength[items] = self.hand_strength[first + j];
                self.size[items] = same.count_ones() as f32;
                self.groups[0][items] = class as u16;
                for s in start..4 {
                    self.groups[s][items] = self.local[s][first + j];
                }
                self.item[first + j] = item;
                self.item_of[self.combos[first + j] as usize] = item;
                items += (earliest == j) as usize;
            }
        }
        self.strength.truncate(items);
        self.size.truncate(items);
        self.groups.iter_mut().for_each(|g| g.truncate(items));
    }

    /// Makes every hand an item of its own.
    fn keep_apart(&mut self, start: usize) {
        let hands = self.combos.len();
        self.item.clear();
        self.item.extend(0..hands as u16);
        self.size.clear();
        self.size.resize(hands, 1.0);
        self.strength.clear();
        self.strength.extend_from_slice(&self.hand_strength[..hands]);
        self.combos.iter().enumerate().for_each(|(i, &c)| self.item_of[c as usize] = i as u16);
        self.groups[0].clear();
        self.groups[0].extend(self.combos.iter().map(|&c| COMBO_CLASS[c as usize] as u16));
        for s in start..4 {
            self.groups[s].clear();
            self.groups[s].extend_from_slice(&self.local[s][..hands]);
        }
    }

    /// Works out how likely the player `hero` is to hold each item.
    pub fn weigh(&mut self, model: &CardModel, deal: &Deal, hero: usize) {
        self.dead = (0..model.num_players).filter(|&p| p != hero).fold(0, |m, p| m | COMBO_MASKS[deal.hands[p] as usize]);
        self.weight.clear();
        if model.is_uniform(hero) {
            // Take the hands that use dead cards out of the totals.
            self.weight.extend_from_slice(&self.size);
            let mut free = !(deal.runs[0].mask | self.dead) & ((1 << NUM_CARDS) - 1);
            let left = free.count_ones();
            let mut dead = self.dead;
            while dead != 0 {
                let card = Card(dead.trailing_zeros() as u8);
                dead &= dead - 1;
                let mut others = free;
                while others != 0 {
                    let other = Card(others.trailing_zeros() as u8);
                    others &= others - 1;
                    self.weight[self.item_of[combo_index(card, other)] as usize] -= 1.0;
                }
                // Pairs of dead cards are taken out once.
                free |= card.mask();
            }
            self.scale = 2.0 / (left * (left - 1)) as f32;
        } else {
            self.weight.resize(self.len(), 0.0);
            let range = &model.ranges[hero];
            for (&c, &item) in self.combos.iter().zip(&self.item) {
                let live = (COMBO_MASKS[c as usize] & self.dead == 0) as u8 as f32;
                self.weight[item as usize] += range[c as usize] * live;
            }
            self.scale = 1.0 / self.weight.iter().sum::<f32>();
        }
        self.weight.iter_mut().for_each(|w| *w *= self.scale);
    }

    /// Calls `f(combo, item, probability)` for every hand on the list. The probability is zero
    /// if the current player cannot hold it.
    #[inline(always)]
    pub fn for_each_hand(&self, model: &CardModel, hero: usize, mut f: impl FnMut(u16, u16, f32)) {
        let range = &model.ranges[hero];
        // Uniform ranges count hands no matter how large their common weight is.
        let unit = if model.is_uniform(hero) { range.iter().copied().fold(0.0, f32::max) } else { 1.0 };
        let scale = self.scale / unit;
        for (&c, &item) in self.combos.iter().zip(&self.item) {
            let live = (COMBO_MASKS[c as usize] & self.dead == 0) as u8 as f32;
            f(c, item, range[c as usize] * live * scale);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abstraction::Assignment;
    use crate::range::Range;

    fn model(board: &str, ranges: &[&str]) -> CardModel {
        let known = parse_cards(board).unwrap();
        let hands = || Grouping::Hands { known: known.len() };
        let ranges = ranges.iter().map(|r| Range::parse(r).unwrap().weights).collect::<Vec<_>>();
        let groupings = if known.is_empty() {
            [Grouping::Classes, hands(), hands(), hands()]
        } else {
            [hands(), hands(), hands(), hands()]
        };
        CardModel::new(ranges.len(), known, ranges, groupings).unwrap()
    }

    #[test]
    fn hands_follow_the_ranges() {
        // AK and AQ clash with AA often enough to notice if rejection were wrong.
        let m = model("Ah7d2c", &["AA,KK:0.5", "AK,AQ:0.25,22"]);
        let mut deal = Deal::new(2);
        let mut rng = Rng::new(5, 0);
        let mut counts = std::collections::HashMap::new();
        let n = 200_000;
        for _ in 0..n {
            m.deal(&mut rng, &mut deal);
            let masks = [COMBO_MASKS[deal.hands[0] as usize], COMBO_MASKS[deal.hands[1] as usize]];
            assert!(masks[0] & masks[1] == 0);
            for r in &deal.runs {
                assert_eq!(r.mask.count_ones(), 5);
                assert!((masks[0] | masks[1]) & r.mask == 0 && r.board[..3] == m.board[..]);
            }
            *counts.entry((deal.hands[0], deal.hands[1])).or_insert(0u32) += 1;
        }
        let mut total = 0.0;
        let weight = |a: usize, b: usize| {
            let ok = COMBO_MASKS[a] & COMBO_MASKS[b] == 0;
            if ok { m.ranges[0][a] as f64 * m.ranges[1][b] as f64 } else { 0.0 }
        };
        (0..NUM_COMBOS).for_each(|a| (0..NUM_COMBOS).for_each(|b| total += weight(a, b)));
        for (&(a, b), &count) in &counts {
            let expected = weight(a as usize, b as usize) / total * n as f64;
            assert!((count as f64 - expected).abs() < 5.0 * expected.sqrt() + 1.0, "{count} vs {expected}");
        }
    }

    /// Weights by item have to match those worked out hand by hand.
    fn check_weights(m: &CardModel, deal: &Deal, items: &mut Items) {
        for hero in 0..m.num_players {
            items.weigh(m, deal, hero);
            let dead = (0..m.num_players).filter(|&p| p != hero).fold(deal.runs[0].mask, |d, p| d | COMBO_MASKS[deal.hands[p] as usize]);
            let possible = |c: usize| COMBO_MASKS[c] & dead == 0 && m.ranges[hero][c] > 0.0;
            let total: f32 = (0..NUM_COMBOS).filter(|&c| possible(c)).map(|c| m.ranges[hero][c]).sum();
            let (mut seen, mut sums) = (0, vec![0.0; items.len()]);
            items.for_each_hand(m, hero, |c, item, w| {
                if w == 0.0 {
                    return;
                }
                assert!(possible(c as usize) && (w - m.ranges[hero][c as usize] / total).abs() < 1e-6);
                sums[item as usize] += w;
                seen += 1;
            });
            assert_eq!(seen, (0..NUM_COMBOS).filter(|&c| possible(c)).count());
            assert!(items.weight.iter().zip(&sums).all(|(a, b)| (a - b).abs() < 1e-6));
            assert!((sums.iter().sum::<f32>() - 1.0).abs() < 1e-4);
        }
    }

    #[test]
    fn items_are_the_possible_hands() {
        let m = model("", &["random", "random", "22+,A2+,K9:0.3,72o"]);
        let mut deal = Deal::new(3);
        let mut items = Items::default();
        for d in 0..20 {
            m.deal(&mut Rng::new(1, d), &mut deal);
            items.list(&m, &deal);
            // 52 cards without five on the board.
            assert_eq!((items.combos.len(), items.len()), (47 * 46 / 2, 47 * 46 / 2));
            assert!(items.groups[0].iter().zip(&items.combos).all(|(&g, &c)| g == COMBO_CLASS[c as usize] as u16));
            check_weights(&m, &deal, &mut items);
        }
        let turn = &m.groupings[2];
        assert_eq!((turn.slices(2), turn.len()), (52usize.pow(4), 1326));
        assert!(turn.slice(deal.board(2)) < turn.slices(2));
    }

    /// Merged hands must agree in everything that matters later.
    #[test]
    fn equal_hands_are_merged() {
        let mut m = model("KsTd4d", &["random", "22+,A2+,K9:0.3,72o", "random"]);
        let local = |street: u8, k: usize| Grouping::Local(Arc::new(LocalBuckets::new(&m.board, street, k, &m.ranges[0])));
        (m.groupings[2], m.groupings[3]) = (local(2, 40), local(3, 60));
        // The flop needs some table as well; with one bucket it does not matter.
        let blocked = |m: &u64| if m & cards_mask(&parse_cards("KsTd4d").unwrap()) != 0 { BLOCKED } else { 0 };
        let places = COMBO_MASKS.iter().map(blocked).collect();
        let one = Assignment { starts: vec![0, 1], lists: vec![0], places };
        m.groupings[1] = Grouping::Local(Arc::new(LocalBuckets::from_assignment(3, 1, one)));
        let mut deal = Deal::new(1);
        let mut items = Items::default();
        for d in 0..20 {
            m.deal(&mut Rng::new(2, d), &mut deal);
            items.list(&m, &deal);
            assert_eq!(items.combos.len(), 47 * 46 / 2);
            assert!(items.len() < 700 && items.len() > 100, "{}", items.len());
            for (&c, &i) in items.combos.iter().zip(&items.item) {
                assert_eq!(deal.runs[0].strength(c), items.strength[i as usize]);
                for s in 1..4 {
                    let local = items.groups[s][i as usize] as usize;
                    assert_eq!(items.present[s][local], m.groupings[s].on(deal.board(s as u8)).get(c as usize));
                }
            }
            check_weights(&m, &deal, &mut items);
        }
    }
}
