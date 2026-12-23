//! Sampling solver for any number of players from any street, with card abstraction.
//!
//! Monte Carlo counterfactual regret minimisation with external sampling and linearly
//! growing iteration weights. See [`walk`] for how one traversal covers all hands of a player.

mod deal;
mod line;
mod outcomes;
mod persist;
mod query;
#[cfg(test)]
mod tests;
mod walk;

use crate::abstraction::BLOCKED;
use crate::betting::{MAX_PLAYERS, PREFLOP, RIVER};
use crate::cards::{Card, NUM_COMBOS};
use crate::payoff::Payoffs;
use crate::rng::Rng;
use crate::simd::{F8, LANES, TINY, prefetch};
use crate::table::{Racy, Table};
use crate::tree::{NodeKind, Tree};
pub use deal::{CardModel, Grouping};
use line::{Line, lateness};
use outcomes::Outcomes;
pub use persist::Strategies;
pub use query::{Deviation, Responses, Values};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use walk::{MAX_ACTIONS, MAX_RUNS, Task, Walker};

#[derive(Clone, Debug)]
pub struct Options {
    /// Boards on which each preflop all-in is evaluated per deal.
    pub runs: usize,
    /// Regrets are kept above minus this many times the largest payoff (times the weight of a
    /// deal), so that actions which looked bad early can recover.
    pub floor: f32,
    pub seed: u64,
    pub threads: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options { runs: 4, floor: 2.0, seed: 1, threads: 0 }
    }
}

/// Where to read strategies from.
#[derive(Clone, Copy)]
pub enum StrategySource<'a> {
    /// Play in proportion to positive regrets.
    Current(&'a Table<f32>),
    /// Average strategy; information sets that were never sampled fall back to regrets.
    Average { sums: &'a Table<f32>, regrets: &'a Table<f32> },
    /// The action with the largest regret; the average strategy where there are none.
    Best { regrets: &'a Table<f32>, otherwise: &'a Table<f32> },
}

impl StrategySource<'_> {
    /// Strategy of the information set whose cells start at `first`.
    ///
    /// # Safety
    /// The cells must exist and only be written to through [`Racy`] meanwhile.
    #[inline(always)]
    unsafe fn row(&self, first: usize, out: &mut [f32]) {
        let read = |table: &Table<f32>, out: &mut [f32]| {
            let mut sum = 0.0;
            for (a, p) in out.iter_mut().enumerate() {
                *p = unsafe { Racy::new(table.as_ptr().add(first + a)) }.get().max(0.0);
                sum += *p;
            }
            if sum > TINY {
                let scale = 1.0 / sum;
                out.iter_mut().for_each(|p| *p *= scale);
            }
            sum > TINY
        };
        let found = match self {
            StrategySource::Current(regrets) => read(regrets, out),
            StrategySource::Average { sums, regrets } => read(sums, out) || read(regrets, out),
            StrategySource::Best { regrets, otherwise } => {
                let cell = |a: usize| unsafe { Racy::new(regrets.as_ptr().add(first + a)) }.get();
                let best = (0..out.len()).fold(0, |b, a| if cell(a) > cell(b) { a } else { b });
                if cell(best) > 0.0 {
                    out.fill(0.0);
                    out[best] = 1.0;
                }
                cell(best) > 0.0 || read(otherwise, out)
            }
        };
        if !found {
            let uniform = 1.0 / out.len() as f32;
            out.fill(uniform);
        }
    }

    /// Strategies of the groups `present` of a node whose cells start at `first`:
    /// `out[action][position in present]`, in `n` rows of `len` vectors.
    ///
    /// # Safety
    /// As for [`Self::row`], and `out` must hold the rows.
    #[inline(always)]
    unsafe fn rows(&self, first: usize, n: usize, present: &[u16], len: usize, out: *mut F8) {
        unsafe {
            // The last vector of each row may have elements to spare.
            (0..n).for_each(|a| *out.add((a + 1) * len - 1) = F8::zero());
            let (row, out) = (len * LANES, out.cast::<f32>());
            if let StrategySource::Current(regrets) = self {
                let cells = regrets.as_ptr().add(first);
                walk::with_const!(n, N => match_regrets::<N>(cells, n, present, row, out));
                return;
            }
            // Only used to evaluate, where speed matters less.
            let mut strategy = [0.0; MAX_ACTIONS];
            for (k, &g) in present.iter().enumerate() {
                self.row(first + g as usize * n, &mut strategy[..n]);
                strategy[..n].iter().enumerate().for_each(|(a, &p)| *out.add(a * row + k) = p);
            }
        }
    }
}

/// Regret matching: probabilities in proportion to positive regrets. `N` is the number of
/// actions `n`, or 0 if it is only known at run time.
///
/// # Safety
/// `cells` must hold `n` values for every group present, and `out` `n` rows of `row` values.
#[inline(always)]
unsafe fn match_regrets<const N: usize>(cells: *mut f32, n: usize, present: &[u16], row: usize, out: *mut f32) {
    let n = if N == 0 { n } else { N };
    let uniform = 1.0 / n as f32;
    unsafe {
        // The regrets are going to be updated soon.
        present.iter().for_each(|&g| prefetch(cells.add(g as usize * n), true));
        for (k, &g) in present.iter().enumerate() {
            let cells = cells.add(g as usize * n);
            let mut sum = 0.0;
            for a in 0..n {
                let positive = Racy::new(cells.add(a)).get().max(0.0);
                *out.add(a * row + k) = positive;
                sum += positive;
            }
            let (scale, extra) = if sum > TINY { (1.0 / sum, 0.0) } else { (0.0, uniform) };
            for a in 0..n {
                let p = out.add(a * row + k);
                *p = *p * scale + extra;
            }
        }
    }
}

/// Mean and standard error of a sampled quantity.
#[derive(Clone, Copy, Debug, Default)]
pub struct Estimate {
    pub mean: f64,
    pub error: f64,
}

/// Running sums for an [`Estimate`] per player.
#[derive(Clone, Copy, Default)]
struct Moments {
    count: f64,
    sum: [f64; MAX_PLAYERS],
    squares: [f64; MAX_PLAYERS],
}

impl Moments {
    fn add(&mut self, values: &[f64; MAX_PLAYERS]) {
        self.count += 1.0;
        for (p, v) in values.iter().enumerate() {
            self.sum[p] += v;
            self.squares[p] += v * v;
        }
    }

    fn merge(mut self, o: Moments) -> Moments {
        self.count += o.count;
        for p in 0..MAX_PLAYERS {
            self.sum[p] += o.sum[p];
            self.squares[p] += o.squares[p];
        }
        self
    }

    fn estimates(&self, players: usize) -> Vec<Estimate> {
        let n = self.count.max(1.0);
        (0..players)
            .map(|p| {
                let mean = self.sum[p] / n;
                let variance = (self.squares[p] / n - mean * mean).max(0.0);
                Estimate { mean, error: (variance / (n - 1.0).max(1.0)).sqrt() }
            })
            .collect()
    }
}

pub struct Solver {
    pub tree: Arc<Tree>,
    pub payoffs: Payoffs,
    pub cards: CardModel,
    pub options: Options,
    outcomes: Outcomes,
    /// Lower limit of regrets, per unit of a deal's weight.
    floor: f32,
    some_terminal: Vec<u32>,
    /// The hand that was played, if the solve is about one.
    line: Line,
    /// Players who are in at the start.
    seated: u16,
    /// First cell of each decision node. A node's cells are `[runout][group][action]`.
    offsets: Vec<u64>,
    regrets: Table<f32>,
    sums: Table<f32>,
    arena_len: usize,
    deals: u64,
    pool: rayon::ThreadPool,
}

/// Cells per table for a tree and grouping.
pub fn count_cells(tree: &Tree, cards: &CardModel) -> u64 {
    tree.nodes.iter().filter(|n| n.kind == NodeKind::Decision).map(|n| node_cells(n.street, n.num_actions, cards)).sum()
}

fn node_cells(street: u8, actions: u8, cards: &CardModel) -> u64 {
    let grouping = &cards.groupings[street as usize];
    grouping.slices(street) as u64 * actions as u64 * grouping.len() as u64
}

impl Solver {
    pub fn new(tree: Arc<Tree>, payoffs: Payoffs, cards: CardModel, options: Options) -> Result<Solver, String> {
        if tree.nodes.iter().any(|n| n.num_actions as usize > MAX_ACTIONS) {
            return Err(format!("at most {MAX_ACTIONS} actions per decision are supported"));
        }
        assert!((1..=MAX_RUNS).contains(&options.runs));
        let pool =
            rayon::ThreadPoolBuilder::new().num_threads(options.threads).build().map_err(|e| e.to_string())?;
        let outcomes = pool.install(|| Outcomes::new(&tree, &payoffs))?;
        // More groups than hands are never present at once.
        let len: [usize; 4] = std::array::from_fn(|s| cards.groupings[s].len().min(NUM_COMBOS).div_ceil(LANES));

        let mut offsets = Vec::with_capacity(tree.num_decisions);
        let mut total = 0;
        // Decision nodes are numbered depth first, so a line's nodes end up close together.
        let mut decisions: Vec<&crate::tree::Node> = tree.nodes.iter().filter(|n| n.kind == NodeKind::Decision).collect();
        decisions.sort_unstable_by_key(|n| n.index);
        for n in decisions {
            offsets.push(total);
            total += node_cells(n.street, n.num_actions, &cards);
        }

        // Stack space needed below each node: every decision might be the hero's.
        let mut need = vec![0usize; tree.nodes.len()];
        for (i, n) in tree.nodes.iter().enumerate().rev().filter(|(_, n)| n.kind == NodeKind::Decision) {
            let row = len[n.street as usize];
            // Two rows for entering a street, three per action to choose one.
            need[i] = 2 * row + (2 * n.num_actions as usize + 1) * row + n.children().map(|c| need[c]).max().unwrap_or(0);
        }
        // On a line that was played, a row for every action and one more.
        let more: usize = tree.line.iter().map(|&(node, _)| tree.nodes[node as usize].num_actions as usize + 1).sum();
        let arena_len = need[0] + more * len.iter().max().unwrap();
        Ok(Solver {
            some_terminal: outcomes::some_terminal(&tree),
            line: Line::new(&tree, &payoffs, &cards)?,
            seated: tree.rules.start().0.active(),
            floor: options.floor * outcomes.largest(),
            regrets: Table::zeroed(total as usize, true)?,
            sums: Table::zeroed(total as usize, true)?,
            tree,
            payoffs,
            cards,
            options,
            outcomes,
            offsets,
            arena_len,
            deals: 0,
            pool,
        })
    }

    /// Deals sampled so far.
    pub fn deals(&self) -> u64 {
        self.deals
    }

    fn runs(&self, street: u8) -> usize {
        if street == PREFLOP { self.options.runs } else { 1 }
    }

    fn average(&self) -> StrategySource<'_> {
        StrategySource::Average { sums: &self.sums, regrets: &self.regrets }
    }

    /// Runs `work(walker, d)` for deals `d` in `from..to` on all threads, each on its own
    /// random cards, and returns the first deal that was not worked on. Stops early once
    /// `stop` returns true.
    #[allow(clippy::too_many_arguments)]
    fn for_deals<'a, T: Send>(
        &'a self,
        range: std::ops::Range<u64>,
        seed: u64,
        cards: &'a CardModel,
        task: Task<'a>,
        stop: &(dyn Fn() -> bool + Sync),
        start: impl Fn() -> T + Sync,
        work: impl Fn(&mut Walker<'a>, u64, &mut T) + Sync,
    ) -> (u64, Vec<T>) {
        let counter = AtomicU64::new(range.start);
        let results = self.pool.broadcast(|_| {
            let mut walker = Walker::new(self, cards, task);
            let mut result = start();
            while !stop() {
                let d = counter.fetch_add(1, Ordering::Relaxed);
                if d >= range.end {
                    break;
                }
                walker.deal(Rng::new(seed, d));
                work(&mut walker, d, &mut result);
            }
            result
        });
        (counter.into_inner().min(range.end), results)
    }

    /// Samples up to `deals` more deals, updating every player on each. Returns what the
    /// players made on average while learning.
    pub fn run(&mut self, deals: u64, stop: &(dyn Fn() -> bool + Sync)) -> Vec<Estimate> {
        let players = self.cards.num_players;
        self.line.refresh();
        let current = StrategySource::Current(&self.regrets);
        let task =
            Task { hero: current, others: current, learn: Some(&self.regrets), average: Some(&self.sums), weights: [0.0; 2] };
        let range = self.deals..self.deals.saturating_add(deals);
        let (end, results) =
            self.for_deals(range, self.options.seed, &self.cards, task, stop, Moments::default, |walker, d, moments| {
                let weight = (d + 1) as f32 * 1e-3;
                // The strategy sums would outgrow the precision of an `f32` if every deal of a
                // very long solve were added to them, so later ones are thinned out.
                let every = 1 + d / 100_000_000;
                walker.task.weights = [weight, if d.is_multiple_of(every) { weight * every as f32 } else { 0.0 }];
                walker.late = lateness(d);
                let mut values = [0.0; MAX_PLAYERS];
                (0..players).for_each(|p| values[p] = walker.traverse(p));
                moments.add(&values);
            });
        self.deals = end;
        results.into_iter().fold(Moments::default(), Moments::merge).estimates(players)
    }

    /// Expected payoffs of the average strategies, estimated from up to `deals` random deals.
    pub fn evaluate(&self, deals: u64, seed: u64, stop: &(dyn Fn() -> bool + Sync)) -> Vec<Estimate> {
        let players = self.cards.num_players;
        let task = Task { hero: self.average(), others: self.average(), learn: None, average: None, weights: [0.0; 2] };
        let (_, results) =
            self.for_deals(0..deals, seed ^ 0xE7A1, &self.cards, task, stop, Moments::default, |walker, _, moments| {
                let mut values = [0.0; MAX_PLAYERS];
                (0..players).for_each(|p| values[p] = walker.traverse(p));
                moments.add(&values);
            });
        results.into_iter().fold(Moments::default(), Moments::merge).estimates(players)
    }

    /// Average strategy of the given hands at a decision node: `out[action * hands + i]`,
    /// zero for hands blocked by the board.
    pub fn strategy(&self, node: usize, board: &[Card], combos: &[u16], out: &mut [f32]) {
        let node = &self.tree.nodes[node];
        let n = node.num_actions as usize;
        assert_eq!(out.len(), n * combos.len());
        let grouping = &self.cards.groupings[node.street as usize];
        let lookup = grouping.on(board);
        let first = self.offsets[node.index as usize] as usize + grouping.slice(board) * grouping.len() * n;
        let source = self.average();
        let mut row = [0.0; MAX_ACTIONS];
        for (i, &c) in combos.iter().enumerate() {
            let group = lookup.get(c as usize);
            if group == BLOCKED {
                (0..n).for_each(|a| out[a * combos.len() + i] = 0.0);
                continue;
            }
            // SAFETY: the cells belong to this node, and training needs `&mut self`.
            unsafe { source.row(first + group as usize * n, &mut row[..n]) };
            (0..n).for_each(|a| out[a * combos.len() + i] = row[a]);
        }
    }

    /// Bytes reserved for tables; memory is only used for parts that are visited.
    pub fn table_bytes(&self) -> usize {
        2 * 4 * self.regrets.as_slice().len()
    }
}

const _: () = assert!(RIVER == 3);
