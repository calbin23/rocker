//! Exact solver for heads-up postflop spots: no card abstraction, full ranges.
//!
//! The algorithm is discounted counterfactual regret minimisation with alternating updates.
//! Every iteration traverses the whole game, so the exploitability of the result can be, and
//! is, computed exactly.

mod kernels;
mod layout;
mod persist;
mod query;
#[cfg(test)]
mod tests;

use crate::cards::{Card, NUM_COMBOS};
use crate::payoff::Payoffs;
use crate::simd::{Cell, Half, to_blocks};
use crate::tree::Tree;
use kernels::{Discount, Elapsed, Mode, Pass, Tables, Update, Workspace, compatible_reach};
use layout::Layout;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

pub use persist::Strategies;
pub use query::NodeView;

/// How old iterations are weighted (see README for the measurements behind the default).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Schedule {
    /// Discounted CFR (Brown & Sandholm 2019).
    Dcfr { alpha: f32, beta: f32, gamma: f32 },
    /// Discounted CFR+ (Xu et al. 2024): as DCFR but regrets never go below zero.
    DcfrPlus { alpha: f32, gamma: f32 },
    /// Hyperparameter schedule HS-DCFR(gamma) (Zhang, McAleer & Sandholm 2026) for a run of
    /// `horizon` iterations.
    Hs { gamma: f32, horizon: u32 },
}

impl Schedule {
    fn clips(&self) -> bool {
        matches!(self, Schedule::DcfrPlus { .. })
    }

    /// Discounts applied to the tables at the start of an iteration (numbered from 1).
    fn discount(&self, iteration: u32) -> Discount {
        // The tables hold the result of iteration t - 1.
        let t = (iteration - 1) as f32;
        let (alpha, beta, gamma) = match *self {
            Schedule::Dcfr { alpha, beta, gamma } => (alpha, beta, gamma),
            Schedule::DcfrPlus { alpha, gamma } => (alpha, 0.0, gamma),
            Schedule::Hs { gamma, horizon } => {
                let progress = (iteration as f32 / horizon as f32).min(1.0);
                (1.0 + 3.0 * progress, -1.0 - 2.0 * progress, gamma - 5.0 * progress)
            }
        };
        if t == 0.0 {
            // Nothing is stored yet; any factor will do.
            return Discount { positive: 1.0, negative: 1.0, sums: 1.0 };
        }
        let discount = |power: f32| {
            let w = t.powf(power);
            if w.is_finite() { w / (w + 1.0) } else { 1.0 }
        };
        Discount { positive: discount(alpha), negative: discount(beta), sums: (t / (t + 1.0)).powf(gamma) }
    }
}

impl Default for Schedule {
    fn default() -> Self {
        Schedule::Dcfr { alpha: 1.5, beta: 0.0, gamma: 4.0 }
    }
}

/// How much of the time the opponent acts at random in the updates of an iteration.
///
/// Lines that nobody takes at the moment are not trained either, and have to be learned all over
/// again once somebody finds a use for them, which sets the whole solve back. A little of
/// everything in the first iterations gives sensible answers to unusual lines from the start.
/// It fades faster than the solution improves and ends once it no longer matters.
fn tremble(iteration: u32) -> f32 {
    if iteration <= 100 { (iteration as f32).powi(-2) } else { 0.0 }
}

/// Quality of the current average strategies.
#[derive(Clone, Copy, Debug, Default)]
pub struct Evaluation {
    /// Expected payoff of each player (payoff units).
    pub ev: [f64; 2],
    /// Expected payoff of a best response to the other player's strategy.
    pub best_response: [f64; 2],
}

impl Evaluation {
    /// Mean gain available from deviating; zero at an equilibrium.
    pub fn exploitability(&self) -> f64 {
        (0..2).map(|p| (self.best_response[p] - self.ev[p]).max(0.0)).sum::<f64>() / 2.0
    }
}

pub struct Solver<C> {
    pub tree: Arc<Tree>,
    layout: Layout,
    tables: Tables<C>,
    linear: bool,
    iteration: u32,
    schedule: Schedule,
    elapsed: Vec<Elapsed>,
    pool: rayon::ThreadPool,
    root_workspace: Mutex<Vec<Workspace>>,
    workspaces: Vec<Mutex<Vec<Workspace>>>,
    /// Weight of all compatible hand pairs.
    pairs: f64,
}

/// A spot with all its boards worked out but without tables yet.
pub struct Prepared {
    tree: Arc<Tree>,
    layout: Layout,
    linear: bool,
    pool: rayon::ThreadPool,
}

impl Prepared {
    pub fn new(
        tree: Arc<Tree>,
        payoffs: &Payoffs,
        board: &[Card],
        ranges: [&[f32; NUM_COMBOS]; 2],
        threads: usize,
    ) -> Result<Prepared, String> {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().map_err(|e| e.to_string())?;
        let layout = pool.install(|| Layout::new(&tree, payoffs, board, ranges))?;
        Ok(Prepared { tree, layout, linear: payoffs.is_linear(), pool })
    }

    /// Bytes that the tables will take with cells of type `C`.
    pub fn table_bytes<C>(&self) -> usize {
        self.layout.num_cells.iter().sum::<usize>() * 2 * size_of::<C>()
    }

    /// Runouts that are solved separately, on the turn and on the river.
    pub fn runouts(&self) -> [usize; 2] {
        [self.layout.levels[1].len(), self.layout.levels[2].len()]
    }

    pub fn solver<C: Cell>(self) -> Result<Solver<C>, String> {
        let Prepared { tree, layout, linear, pool } = self;
        let tables = Tables::new(&layout)?;
        let first = layout.first_street;
        let workspaces = (0..=pool.current_num_threads())
            .map(|_| Mutex::new(if first < 3 { Workspace::for_streets(&layout, first + 1) } else { Vec::new() }))
            .collect();
        let root = &layout.levels[first as usize - 1][0];
        let compatible = compatible_reach(root, 0, &layout.weights[1]);
        let pairs = compatible.iter().zip(&layout.weights[0]).map(|(&c, &w)| c as f64 * w as f64).sum();
        Ok(Solver {
            root_workspace: Mutex::new(Workspace::for_streets(&layout, first)),
            workspaces,
            linear,
            tree,
            layout,
            tables,
            iteration: 0,
            schedule: Schedule::default(),
            elapsed: vec![Elapsed::default()],
            pool,
            pairs,
        })
    }
}

impl<C: Cell> Solver<C> {
    pub fn new(
        tree: Arc<Tree>,
        payoffs: &Payoffs,
        board: &[Card],
        ranges: [&[f32; NUM_COMBOS]; 2],
        threads: usize,
    ) -> Result<Self, String> {
        Prepared::new(tree, payoffs, board, ranges, threads)?.solver()
    }

    pub fn iteration(&self) -> u32 {
        self.iteration
    }

    /// Bytes used by the regret and strategy tables.
    pub fn table_bytes(&self) -> usize {
        self.layout.num_cells.iter().sum::<usize>() * 2 * size_of::<C>()
    }

    /// Changes how the following iterations are weighted.
    pub fn set_schedule(&mut self, schedule: Schedule) {
        self.schedule = schedule;
    }

    pub fn schedule(&self) -> Schedule {
        self.schedule
    }

    /// Threads that work on the solve.
    pub fn threads(&self) -> usize {
        self.pool.current_num_threads()
    }

    /// Runs one iteration: each player updates once against the other.
    pub fn step(&mut self) {
        self.begin_iteration();
        (0..2).for_each(|hero| self.train(hero));
    }

    fn begin_iteration(&mut self) {
        self.iteration += 1;
        let d = self.schedule.discount(self.iteration);
        let logs = [d.positive, d.negative, d.sums].map(|x| f64::from(x).ln());
        let last = self.elapsed.last().unwrap();
        let logs: [f64; 3] = std::array::from_fn(|i| last.logs[i] + logs[i]);
        self.elapsed.push(Elapsed { logs, weight: last.weight + (-logs[2]).exp() });
    }

    fn train(&self, hero: usize) {
        let clip = self.schedule.clips();
        let tremble = tremble(self.iteration);
        self.pass(hero, Mode::Train(Update { iteration: self.iteration, elapsed: &self.elapsed, clip, tremble }));
    }

    /// Runs a pass from the root and returns the hero's value vectors.
    fn pass(&self, hero: usize, mode: Mode) -> [Vec<f32>; 2] {
        let mut ws = self.root_workspace.lock().unwrap();
        for (dst, player) in [(true, 1 - hero), (false, hero)] {
            let weights = to_blocks(&self.layout.weights[player]);
            let buffer = if dst { &mut ws[0].reach } else { &mut ws[0].own };
            buffer[..weights.len()].copy_from_slice(&weights);
        }
        let pass = Pass { layout: &self.layout, tables: &self.tables, hero, mode, linear: self.linear };
        struct Exclusive<'a>(&'a mut Vec<Workspace>);
        let ws = Exclusive(&mut ws);
        self.pool.install(move || {
            let ws = ws;
            // SAFETY: passes only start here, one at a time (the root workspace is locked), and
            // the workspaces were sized for this layout.
            unsafe { pass.run(0, 0, ws.0, Some(&self.workspaces), None) };
            [0, 1].map(|v| ws.0[0].out[v].iter().flat_map(|x| x.to_array()).collect())
        })
    }

    /// Exact expected values and best-response values of the average strategies.
    pub fn evaluate(&self) -> Evaluation {
        let mut e = Evaluation::default();
        for hero in 0..2 {
            let values = self.pass(hero, Mode::Evaluate);
            let total = |v: &[f32]| {
                v.iter().zip(&self.layout.weights[hero]).map(|(&v, &w)| v as f64 * w as f64).sum::<f64>() / self.pairs
            };
            e.ev[hero] = total(&values[0]);
            e.best_response[hero] = total(&values[1]);
        }
        e
    }
}

pub type FullSolver = Solver<f32>;
pub type CompactSolver = Solver<Half>;
