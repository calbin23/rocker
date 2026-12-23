//! Questions about a solution that need more than a table lookup: who holds what at a node,
//! what each hand earns there, and how much a player could gain by playing differently.

use super::*;
use crate::betting::Action;
use crate::cards::{COMBO_MASKS, NUM_COMBOS, cards_mask};
use rayon::prelude::*;

/// What each hand of a player expects at a node, with standard errors. There is one row per
/// action for the player to act and a single one for anybody else.
pub struct Values {
    /// `[row][combo]`. Hands that never came up have a zero here and an infinite error.
    pub mean: Vec<Vec<f32>>,
    pub error: Vec<Vec<f32>>,
}

/// A player's best try at exploiting the others' average strategies.
#[derive(Clone, Copy, Debug)]
pub struct Deviation {
    /// Expected payoff of the player's average strategy.
    pub ev: Estimate,
    /// What the response gains on top.
    pub gain: Estimate,
    /// Deals on which this was measured.
    pub deals: u64,
}

/// Strategies in training that exploit the others, one per player. Every decision belongs to
/// one player only, so a single table holds them all.
pub struct Responses {
    regrets: Table<f32>,
    /// Deals behind each of them.
    learned: [u64; MAX_PLAYERS],
}

/// Deals of a test before its result is looked at.
const TEST_DEALS: u64 = 20_000;

impl Solver {
    /// Probability that each player holds a combo and plays to a node, given the cards on the
    /// table (all combos start out as in the player's range).
    pub fn reach(&self, node: usize, board: &[Card]) -> Vec<Box<[f32; NUM_COMBOS]>> {
        let mask = cards_mask(board);
        let mut reach = self.cards.ranges.clone();
        for r in &mut reach {
            (0..NUM_COMBOS).filter(|&c| COMBO_MASKS[c] & mask != 0).for_each(|c| r[c] = 0.0);
        }
        let combos: Vec<u16> = (0..NUM_COMBOS as u16).collect();
        for step in self.tree.path(node).windows(2) {
            let from = &self.tree.nodes[step[0]];
            let n = from.num_actions as usize;
            let mut strategy = vec![0.0; n * NUM_COMBOS];
            let known = if from.street == PREFLOP { 0 } else { from.street as usize + 2 };
            self.strategy(step[0], &board[..known], &combos, &mut strategy);
            let taken = step[1] - from.first_child as usize;
            let slip = self.slips(step[0], &board[..known]);
            let mut row = [0.0; MAX_ACTIONS];
            for (c, r) in reach[from.player as usize].iter_mut().enumerate().filter(|(_, r)| **r > 0.0) {
                (0..n).for_each(|a| row[a] = strategy[a * NUM_COMBOS + c]);
                slip(c, &mut row[..n]);
                *r *= row[taken];
            }
        }
        reach
    }

    /// Turns the strategy of a combo at a node into what it really does. The two only differ on a
    /// line that was played, see [`line`].
    pub(super) fn slips(&self, node: usize, board: &[Card]) -> impl Fn(usize, &mut [f32]) + '_ {
        let k = self.line.from(node);
        let grouping = &self.cards.groupings[self.tree.nodes[node].street as usize];
        let on_line = (k < self.line.len()).then(|| (grouping.on(board), grouping.slice(board) * grouping.len()));
        move |combo, sigma| {
            if let Some((lookup, first)) = &on_line
                && lookup.get(combo) != BLOCKED
            {
                self.line.mix(k, first + lookup.get(combo) as usize, sigma);
            }
        }
    }

    /// Estimates what every hand of a player who is still in expects at a node, by dealing the
    /// others hands they would hold there.
    pub fn values(
        &self,
        node: usize,
        board: &[Card],
        player: usize,
        deals: u64,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<Values, String> {
        let at = &self.tree.nodes[node];
        let mut ranges = self.reach(node, board);
        // Value every hand, not only those that get here.
        ranges[player].iter_mut().zip(self.cards.ranges[player].iter()).for_each(|(r, &w)| *r = (w > 0.0) as u8 as f32);
        let cards = self.cards.resume(board.to_vec(), ranges)?;
        let alive = self.tree.state_at(node).active() & !(1 << player);
        let acting = at.kind == NodeKind::Decision && at.player as usize == player;
        let rows = if acting { at.children() } else { node..node + 1 };
        let task = Task { hero: self.average(), others: self.average(), learn: None, average: None, weights: [0.0; 2] };
        let start = || vec![[0.0f64; 3]; rows.len() * NUM_COMBOS];
        let (_, parts) = self.for_deals(0..deals, 0x9E37, &cards, task, stop, start, |walker, _, sums| {
            for (id, sums) in rows.clone().zip(sums.chunks_exact_mut(NUM_COMBOS)) {
                let folded = acting && self.tree.actions[id] == Action::Fold;
                walker.hand_values(player, id, alive, folded, |combo, weight, value| {
                    let (w, v) = (weight as f64, value as f64);
                    let cell = &mut sums[combo as usize];
                    *cell = [cell[0] + w, cell[1] + w * v, cell[2] + w * v * v];
                });
            }
        });
        let possible = cards.ranges[player].iter().filter(|&&r| r > 0.0).count() as f64;
        let mut result = Values { mean: Vec::new(), error: Vec::new() };
        for row in 0..rows.len() {
            let cells = (0..NUM_COMBOS).map(|c| {
                let sum = |k: usize| parts.iter().map(|p| p[row * NUM_COMBOS + c][k]).sum::<f64>();
                let (w, v, sq) = (sum(0), sum(1), sum(2));
                if w == 0.0 {
                    return (0.0, f32::INFINITY);
                }
                let mean = v / w;
                // All deals weigh about the same, one over the number of possible hands.
                let count = (w * possible).max(1.0);
                (mean as f32, ((sq / w - mean * mean).max(0.0) / count).sqrt() as f32)
            });
            let (mean, error) = cells.unzip();
            result.mean.push(mean);
            result.error.push(error);
        }
        Ok(result)
    }

    /// Counter-strategies for all players as they are before any training, see [`Self::start_over`].
    pub fn responses(&self) -> Result<Responses, String> {
        let mut responses = Responses { regrets: Table::zeroed(self.regrets.len(), true)?, learned: [0; MAX_PLAYERS] };
        self.start_over(&mut responses);
        Ok(responses)
    }

    /// Lets counter-strategies start from the solver's own regrets. These tell what has done best
    /// against the others over all deals so far, which is not far from what does best against
    /// their average strategies.
    pub fn start_over(&self, responses: &mut Responses) {
        const PART: usize = 1 << 16;
        let (from, to) = (self.regrets.as_slice(), responses.regrets.as_mut_slice());
        let copy = |(to, from): (&mut [f32], &[f32])| {
            let known = from.iter().any(|&r| r != 0.0);
            // Untouched memory is zero already and need not be claimed.
            if known || to.iter().any(|&r| r != 0.0) {
                to.copy_from_slice(from);
            }
            known
        };
        let known = self.pool.install(|| to.par_chunks_mut(PART).zip(from.par_chunks(PART)).map(copy).reduce(|| false, |a, b| a | b));
        // There are no regrets if only the strategies were kept.
        responses.learned = [if known { self.deals } else { 0 }; MAX_PLAYERS];
    }

    /// Trains the response of one player to the others' average strategies on so many more
    /// deals, or until `stop` says so.
    pub fn train(&self, responses: &mut Responses, hero: usize, deals: u64, stop: &(dyn Fn() -> bool + Sync)) {
        let regrets = &responses.regrets;
        let task = Task {
            hero: StrategySource::Current(regrets),
            others: self.average(),
            learn: Some(regrets),
            average: None,
            weights: [0.0; 2],
        };
        let from = responses.learned[hero];
        let range = from..from.saturating_add(deals);
        let (end, _) = self.for_deals(range, self.options.seed ^ 0xBE57, &self.cards, task, stop, || (), |walker, d, _| {
            walker.task.weights = [(d + 1) as f32 * 1e-3, 0.0];
            walker.traverse(hero);
            // This can take minutes; let short questions about the solution go first.
            rayon::yield_local();
        });
        responses.learned[hero] = end;
    }

    /// Measures what a response gains over the player's own average strategy, on new deals until
    /// the result is good `enough` or `stop` says so. No response within the abstraction can gain
    /// less than this in expectation, so it is a lower bound on what the best one gains.
    pub fn test(
        &self,
        responses: &Responses,
        hero: usize,
        enough: &dyn Fn(&Deviation) -> bool,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Deviation {
        let others = self.average();
        let best = StrategySource::Best { regrets: &responses.regrets, otherwise: &self.sums };
        let task = Task { hero: others, others, learn: None, average: None, weights: [0.0; 2] };
        let (mut at, mut moments) = (0, Moments::default());
        loop {
            let (end, parts) =
                self.for_deals(at..at + TEST_DEALS, self.options.seed ^ 0x7E57, &self.cards, task, stop, Moments::default, |walker, _, m| {
                    // The hero tries every action either way, so with the same random numbers both
                    // strategies meet exactly the same cards and replies.
                    let rng = walker.rng.clone();
                    walker.task.hero = others;
                    let plain = walker.traverse(hero);
                    walker.rng = rng;
                    walker.task.hero = best;
                    let mut values = [0.0; MAX_PLAYERS];
                    (values[0], values[1]) = (plain, walker.traverse(hero) - plain);
                    m.add(&values);
                });
            at = end;
            moments = parts.into_iter().fold(moments, Moments::merge);
            let estimates = moments.estimates(2);
            let deviation = Deviation { ev: estimates[0], gain: estimates[1], deals: at };
            if stop() || enough(&deviation) {
                return deviation;
            }
        }
    }
}
