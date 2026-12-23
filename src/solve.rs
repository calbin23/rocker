//! One interface to both engines: sets up a solve from a configuration, runs it, and tells how
//! it is going.

use crate::abstraction::{self, LocalBuckets};
use crate::accuracy::{Found, POWER};
use crate::betting::{PREFLOP, Rules};
use crate::cards::{Card, NUM_COMBOS, cards_mask, parse_cards, COMBO_MASKS};
use crate::config::{Config, Engine, SpotConfig, UNITS_PER_BB};
use crate::exact;
use crate::payoff::Payoffs;
use crate::range::Range;
use crate::sampled::{self, CardModel, Deviation, Estimate, Grouping, Options};
use crate::simd::Half;
use crate::tree::{Tree, TreeStats};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Larger betting trees are refused; not even their strategies would fit in memory.
pub const MAX_NODES: usize = 50_000_000;
/// Time limit of the sampling engine if there are no limits at all.
const DEFAULT_SAMPLING_SECONDS: f64 = 300.0;
/// Entries of a solve's history before it is thinned out.
const MAX_HISTORY: usize = 400;
/// 16-bit tables cannot get much closer to equilibrium than half of this, in percent of the pot.
const FULL_PRECISION_BELOW: f64 = 0.1;

pub enum Solver {
    Exact16(exact::CompactSolver),
    Exact32(exact::FullSolver),
    Sampling(sampled::Solver),
}

/// Runs an expression for either kind of exact solver, and another one for the sampling solver.
macro_rules! dispatch {
    ($solver:expr, $e:ident => $exact:expr, $s:ident => $sampling:expr) => {
        match $solver {
            $crate::solve::Solver::Exact16($e) => $exact,
            $crate::solve::Solver::Exact32($e) => $exact,
            $crate::solve::Solver::Sampling($s) => $sampling,
        }
    };
}
pub(crate) use dispatch;

impl Solver {
    pub fn describe(&self) -> &'static str {
        match self {
            Solver::Exact16(_) => "exact, 16-bit",
            Solver::Exact32(_) => "exact, 32-bit",
            Solver::Sampling(_) => "sampling",
        }
    }
}

/// State of a solve at some moment.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Progress {
    /// Time spent solving so far.
    pub seconds: f64,
    /// Iterations of the exact engine, or deals of the sampling engine.
    pub steps: u64,
    /// Expected payoff of each player: of the average strategies (exact engine), or what they
    /// made while learning since the previous entry (sampling engine).
    pub ev: Vec<f64>,
    /// Standard errors of `ev`; zero for the exact engine.
    pub error: Vec<f64>,
    /// What the players could gain on average by deviating, in percent of the starting pot. The
    /// sampling engine only measures it now and then, if it has a target to reach.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exploitability: Option<f64>,
}

/// What the players could gain on average by deviating from the average strategies while the
/// others stick to them. The exact engine knows it; the sampling engine trains a response for
/// every player, and the best one can gain a little more than that.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Gains {
    /// Steps behind the strategies that were tested.
    pub steps: u64,
    pub ev: Vec<f64>,
    pub ev_error: Vec<f64>,
    pub gain: Vec<f64>,
    pub gain_error: Vec<f64>,
    /// What the pot is worth at the start, in the unit of the payoffs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pot: Option<f64>,
}

impl Gains {
    pub fn add(&mut self, d: Deviation) {
        self.ev.push(d.ev.mean);
        self.ev_error.push(d.ev.error);
        self.gain.push(d.gain.mean);
        self.gain_error.push(d.gain.error);
    }
}

/// When to stop. All limits count from the start of the solve, not from when it was resumed.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Exploitability in percent of the pot. For the sampling engine, 0 means that nobody looks.
    pub target: f64,
    pub steps: u64,
    pub seconds: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Finish {
    /// The strategies are as close to equilibrium as asked for.
    Target,
    Steps,
    Time,
}

pub struct Solution {
    pub config: Config,
    pub tree: Arc<Tree>,
    pub payoffs: Payoffs,
    pub solver: Solver,
    pub limits: Limits,
    pub history: Vec<Progress>,
    /// Expected payoffs of the average strategies, measured when the solve last stopped.
    pub result: Option<Progress>,
    /// What deviating was worth when it was last tested.
    pub gains: Option<Gains>,
    pub seconds: f64,
    /// False if only the average strategies were kept, so solving cannot go on.
    pub resumable: bool,
    /// Steps that were behind the strategies when they were stored.
    stored_steps: u64,
    /// Iteration at which the exact engine's strategies are checked next.
    next_check: u64,
}

/// Size of a solve before it is started.
#[derive(Clone, Debug, Serialize)]
pub struct Forecast {
    pub engine: &'static str,
    pub nodes: u64,
    /// Decisions per street, not counting the cards that may lie.
    pub decisions: [u64; 4],
    pub table_bytes: u64,
    /// Memory that the solver may use, if known.
    pub limit_bytes: Option<u64>,
    pub fits: bool,
    /// Reasons for the choice of engine.
    pub notes: Vec<String>,
}

/// Ranges and board of a spot.
pub fn read_spot(spot: &SpotConfig) -> Result<(Vec<Card>, Vec<Range>), String> {
    let board = parse_cards(&spot.board)?;
    let ranges = spot.ranges.iter().enumerate().map(|(i, r)| {
        Range::parse(r).map_err(|e| format!("range {}: {e}", i + 1))
    });
    Ok((board, ranges.collect::<Result<_, _>>()?))
}

/// Bytes from one of the kernel's lists, which count in units of 1024.
fn kernel_count(list: &str, name: &str) -> Option<u64> {
    let text = std::fs::read_to_string(list).ok()?;
    let line = text.lines().find_map(|l| l.strip_prefix(name))?;
    Some(line.trim().split(' ').next()?.parse::<u64>().ok()? * 1024)
}

/// Memory that this program holds at the moment, apart from files.
pub fn held_memory() -> u64 {
    kernel_count("/proc/self/status", "RssAnon:").unwrap_or(0)
}

/// Most of the memory that is free once `returned` bytes are given back, if that is known.
pub(crate) fn free_memory(returned: u64) -> Option<u64> {
    kernel_count("/proc/meminfo", "MemAvailable:").map(|free| ((free + returned) as f64 * 0.85) as u64)
}

/// Memory that a solve may use if `returned` bytes are given back before it starts.
fn memory_limit(config: &Config, returned: u64) -> Option<u64> {
    match config.solve.max_memory {
        0.0 => free_memory(returned),
        gib => Some((gib * (1u64 << 30) as f64) as u64),
    }
}

pub fn gib(bytes: u64) -> String {
    match bytes as f64 / (1u64 << 30) as f64 {
        x if x >= 0.1 => format!("{x:.2} GiB"),
        x => format!("{:.1} MiB", x * 1024.0),
    }
}

/// How a configuration is going to be solved.
enum Plan {
    Exact { prepared: exact::Prepared, full: bool },
    Sampling,
}

struct Setup {
    rules: Rules,
    payoffs: Payoffs,
    tree: Arc<Tree>,
}

impl Setup {
    fn new(config: &Config) -> Result<Setup, String> {
        let rules = Rules::new(config)?;
        let payoffs = Payoffs::new(&rules)?;
        let tree = Arc::new(Tree::build(&rules, MAX_NODES)?);
        if tree.num_decisions == 0 {
            return Err("nobody has a decision to make in this situation".into());
        }
        Ok(Setup { rules, payoffs, tree })
    }

    fn exact(&self, config: &Config) -> Result<exact::Prepared, String> {
        let (board, ranges) = read_spot(config.spot.as_ref().expect("a spot"))?;
        let weights = [&*ranges[0].weights, &*ranges[1].weights];
        exact::Prepared::new(self.tree.clone(), &self.payoffs, &board, weights, config.solve.threads)
    }

    fn plan(&self, config: &Config, limit: Option<u64>, note: &dyn Fn(&str)) -> Result<Plan, String> {
        let engine = config.solve.engine;
        let heads_up_spot = config.spot.is_some() && self.rules.num_players == 2;
        if !heads_up_spot && engine == Engine::Exact {
            return Err("the exact engine only solves heads-up spots from the flop on; use engine = \"sampling\"".into());
        }
        if !heads_up_spot || engine == Engine::Sampling {
            return Ok(Plan::Sampling);
        }
        let prepared = self.exact(config)?;
        let limit = limit.unwrap_or(u64::MAX);
        let (full, half) = (prepared.table_bytes::<f32>() as u64, prepared.table_bytes::<Half>() as u64);
        let precise = config.solve.target < FULL_PRECISION_BELOW;
        match config.solve.compress {
            Some(false) | None if (precise || config.solve.compress.is_some()) && full <= limit => {
                Ok(Plan::Exact { prepared, full: true })
            }
            Some(true) | None if half <= limit => {
                if precise && config.solve.compress.is_none() {
                    note(&format!("32-bit tables would need {}; using 16 bits, good for about 0.05% of the pot", gib(full)));
                }
                Ok(Plan::Exact { prepared, full: false })
            }
            compress => {
                let needed = if compress == Some(false) { full } else { half };
                if engine == Engine::Exact {
                    return Err(too_large(needed, limit));
                }
                note(&format!("the exact engine would need {}, but may only use {}; sampling instead", gib(needed), gib(limit)));
                Ok(Plan::Sampling)
            }
        }
    }
}

/// Why a solve did not get the engine that suits it best, if that is so.
pub fn compromise(config: &Config, chosen: Kind) -> Option<&'static str> {
    let heads_up_spot = config.spot.as_ref().is_some_and(|s| s.ranges.len() == 2);
    match chosen {
        Kind::Sampling if heads_up_spot && config.solve.engine == Engine::Auto => {
            Some("the exact engine would have needed too much memory")
        }
        Kind::Exact16 if config.solve.target < FULL_PRECISION_BELOW && config.solve.compress.is_none() => {
            Some("32-bit tables would have needed too much memory, and 16 bits are good for about 0.05% of the pot")
        }
        _ => None,
    }
}

fn too_large(needed: u64, limit: u64) -> String {
    format!(
        "this solve needs {} of memory but may only use {}. Use fewer bet sizes or raises, fewer buckets or a smaller \
         max_flop_players, or allow more with max_memory",
        gib(needed),
        gib(limit)
    )
}

/// Checks that `needed` bytes for testing a solve can be had on top of those it takes itself.
pub(crate) fn room_to_test(needed: u64, free: Option<u64>) -> Result<(), String> {
    match free.filter(|&f| needed > f) {
        Some(free) => Err(format!(
            "measuring how exploitable this solve is takes up to {} of memory in addition, but only {} can be used. Close \
             other programs, or test a copy made with `roker compact`, which needs less",
            gib(needed),
            gib(free)
        )),
        None => Ok(()),
    }
}

/// Bytes of the sampling engine's two tables, and of a third one if it has a target to reach.
fn sampling_bytes(config: &Config, first_street: u8, stats: &TreeStats) -> u64 {
    let counts = config.abstraction.counts(first_street);
    let tables = if config.solve.sampling_target > 0.0 { 3 } else { 2 };
    (first_street as usize..4)
        .map(|street| {
            let groups = match street {
                0 => crate::cards::NUM_CLASSES as u64,
                _ if counts[street - 1] > 0 => counts[street - 1] as u64,
                _ => NUM_COMBOS as u64 * 52u64.pow((street - first_street as usize) as u32),
            };
            stats.actions[street] * groups * tables * size_of::<f32>() as u64
        })
        .sum()
}

/// What a solve of this configuration would involve if `returned` bytes of memory are given back
/// before it starts.
pub fn forecast(config: &Config, returned: u64) -> Result<Forecast, String> {
    let rules = Rules::new(config)?;
    let stats = Tree::measure(&rules, MAX_NODES as u64);
    if stats.nodes >= MAX_NODES as u64 {
        return Err(format!("the betting tree has more than {MAX_NODES} nodes; use fewer sizes, raises or callers"));
    }
    let limit = memory_limit(config, returned);
    let fits = |bytes: u64| limit.is_none_or(|l| bytes <= l);
    let notes = RefCell::new(Vec::new());
    let done = |engine, bytes| Forecast {
        engine,
        nodes: stats.nodes,
        decisions: stats.decisions,
        table_bytes: bytes,
        limit_bytes: limit,
        fits: fits(bytes),
        notes: notes.take(),
    };
    let sampling = sampling_bytes(config, rules.first_street, &stats);
    if config.game.is_some() {
        return match config.solve.engine {
            Engine::Exact => Err("the exact engine only solves heads-up spots from the flop on".into()),
            _ => Ok(done("sampling", sampling)),
        };
    }
    let setup = Setup::new(config)?;
    let plan = match setup.plan(config, limit, &|text| notes.borrow_mut().push(text.to_string())) {
        // Too large, unless it fails again: the size tells more than an error.
        Err(_) if config.solve.engine == Engine::Exact => {
            let mut smallest = config.clone();
            smallest.solve.compress.get_or_insert(true);
            setup.plan(&smallest, None, &|_| {})?
        }
        plan => plan?,
    };
    Ok(match plan {
        Plan::Exact { prepared, full: true } => done("exact, 32-bit", prepared.table_bytes::<f32>() as u64),
        Plan::Exact { prepared, full: false } => done("exact, 16-bit", prepared.table_bytes::<Half>() as u64),
        Plan::Sampling => done("sampling", sampling),
    })
}

/// Ranges, and how hands are grouped, for the sampling engine.
fn card_model(config: &Config, rules: &Rules, tree: &Tree, note: &dyn Fn(&str)) -> Result<CardModel, String> {
    let mut counts = config.abstraction.counts(rules.first_street);
    let decisions = tree.stats().decisions;
    let Some(spot) = &config.spot else {
        // Nothing needs to be grouped for streets that are only reached all-in.
        counts.iter_mut().zip(&decisions[1..]).filter(|(_, d)| **d == 0).for_each(|(n, _)| *n = 0);
        let buckets = abstraction::prepare(counts, note)?;
        let [flop, turn, river] = buckets.map(|b| b.map_or(Grouping::Unused, Grouping::Buckets));
        let ranges = (0..rules.num_players).map(|_| Range::full().weights).collect();
        return CardModel::new(rules.num_players, Vec::new(), ranges, [Grouping::Classes, flop, turn, river]);
    };
    let (board, ranges) = read_spot(spot)?;
    let dead = cards_mask(&board);
    let mut held = Box::new([0.0f32; NUM_COMBOS]);
    for r in &ranges {
        let live = |c: &usize| COMBO_MASKS[*c] & dead == 0;
        let total: f32 = (0..NUM_COMBOS).filter(live).map(|c| r.weights[c]).sum();
        (0..NUM_COMBOS).filter(live).for_each(|c| held[c] += r.weights[c] / total.max(f32::MIN_POSITIVE));
    }
    let mut groupings: [Grouping; 4] = std::array::from_fn(|_| Grouping::Hands { known: board.len() });
    for street in rules.first_street + 1..4 {
        let count = counts[street as usize - 1];
        if decisions[street as usize] == 0 {
            groupings[street as usize] = Grouping::Unused;
        } else if count > 0 {
            note(&format!("grouping hands on the {} into {count} buckets", crate::betting::STREET_NAMES[street as usize]));
            groupings[street as usize] = Grouping::Local(Arc::new(LocalBuckets::new(&board, street, count, &held)));
        }
    }
    CardModel::new(rules.num_players, board, ranges.into_iter().map(|r| r.weights).collect(), groupings)
}

impl Limits {
    fn new(config: &Config, solver: &Solver) -> Limits {
        let s = &config.solve;
        let or = |given: f64, default: f64| if given > 0.0 { given } else { default };
        match solver {
            Solver::Sampling(_) => {
                let steps = if s.max_deals > 0 { s.max_deals } else { u64::MAX };
                let ends = s.max_deals > 0 || s.sampling_target > 0.0;
                let default = if ends { f64::INFINITY } else { DEFAULT_SAMPLING_SECONDS };
                Limits { target: s.sampling_target, steps, seconds: or(s.time, default) }
            }
            _ => Limits { target: s.target, steps: s.max_iterations as u64, seconds: or(s.time, f64::INFINITY) },
        }
    }
}

impl Solution {
    /// Sets up a new solve. `note` is told about slow steps and automatic choices.
    pub fn new(config: &Config, note: &dyn Fn(&str)) -> Result<Solution, String> {
        let setup = Setup::new(config)?;
        let limit = memory_limit(config, 0);
        let solver = match setup.plan(config, limit, note)? {
            Plan::Exact { prepared, full: true } => Solver::Exact32(prepared.solver()?),
            Plan::Exact { prepared, full: false } => Solver::Exact16(prepared.solver()?),
            Plan::Sampling => {
                let needed = sampling_bytes(config, setup.rules.first_street, &setup.tree.stats());
                if let Some(limit) = limit.filter(|&l| needed > l) {
                    return Err(too_large(needed, limit));
                }
                let cards = card_model(config, &setup.rules, &setup.tree, note)?;
                Solver::Sampling(Self::sampling(config, &setup, cards)?)
            }
        };
        Ok(Self::assemble(config, setup, solver))
    }

    fn sampling(config: &Config, setup: &Setup, cards: CardModel) -> Result<sampled::Solver, String> {
        let options = Options { seed: config.solve.seed, threads: config.solve.threads, ..Default::default() };
        sampled::Solver::new(setup.tree.clone(), setup.payoffs.clone(), cards, options)
    }

    fn assemble(config: &Config, setup: Setup, solver: Solver) -> Solution {
        Solution {
            config: config.clone(),
            tree: setup.tree,
            payoffs: setup.payoffs,
            limits: Limits::new(config, &solver),
            solver,
            history: Vec::new(),
            result: None,
            gains: None,
            seconds: 0.0,
            resumable: true,
            stored_steps: 0,
            next_check: 10,
        }
    }

    /// The same game with empty tables of a given kind, for loading a stored solve.
    pub(crate) fn blank(
        config: &Config,
        kind: Kind,
        only_strategies: bool,
        cards: impl FnOnce(&Rules) -> Result<CardModel, String>,
    ) -> Result<Solution, String> {
        let setup = Setup::new(config)?;
        let limit = memory_limit(config, 0);
        let check = |bytes: usize| {
            // Regret tables are not touched if there is nothing to put into them.
            let needed = if only_strategies { bytes / 2 } else { bytes } as u64;
            limit.filter(|&l| needed > l).map_or(Ok(()), |l| Err(format!("this solve needs {} of memory but may only use {}", gib(needed), gib(l))))
        };
        let solver = match kind {
            Kind::Exact16 | Kind::Exact32 => {
                let prepared = setup.exact(config)?;
                if kind == Kind::Exact16 {
                    check(prepared.table_bytes::<Half>())?;
                    Solver::Exact16(prepared.solver()?)
                } else {
                    check(prepared.table_bytes::<f32>())?;
                    Solver::Exact32(prepared.solver()?)
                }
            }
            Kind::Sampling => {
                let cards = cards(&setup.rules)?;
                check(sampled::count_cells(&setup.tree, &cards) as usize * 2 * size_of::<f32>())?;
                Solver::Sampling(Self::sampling(config, &setup, cards)?)
            }
        };
        Ok(Self::assemble(config, setup, solver))
    }

    pub fn kind(&self) -> Kind {
        match self.solver {
            Solver::Exact16(_) => Kind::Exact16,
            Solver::Exact32(_) => Kind::Exact32,
            Solver::Sampling(_) => Kind::Sampling,
        }
    }

    /// Iterations or deals done so far.
    pub fn steps(&self) -> u64 {
        if !self.resumable {
            return self.stored_steps;
        }
        dispatch!(&self.solver, e => e.iteration() as u64, s => s.deals())
    }

    pub(crate) fn set_stored_steps(&mut self, steps: u64) {
        self.stored_steps = steps;
        self.next_check = steps + (steps / 8).max(5);
    }

    pub fn table_bytes(&self) -> usize {
        dispatch!(&self.solver, e => e.table_bytes(), s => s.table_bytes())
    }

    /// What is in the pot when the first player acts, in big blinds.
    pub fn starting_pot(&self) -> f64 {
        self.tree.rules.start().0.pot() as f64 / UNITS_PER_BB
    }

    /// Cards on the table when the solve starts.
    pub fn starting_board(&self) -> Vec<Card> {
        self.config.spot.as_ref().map_or(Vec::new(), |s| parse_cards(&s.board).expect("checked before"))
    }

    pub fn starts_preflop(&self) -> bool {
        self.tree.rules.first_street == PREFLOP
    }

    /// Whether going on would end at once.
    pub fn reached(&self) -> Option<Finish> {
        let l = &self.limits;
        let quality = self.history.last().filter(|p| p.steps == self.steps()).and_then(|p| p.exploitability);
        if quality.is_some_and(|q| q <= l.target) {
            Some(Finish::Target)
        } else if self.steps() >= l.steps {
            Some(Finish::Steps)
        } else if self.seconds >= l.seconds {
            Some(Finish::Time)
        } else {
            None
        }
    }

    /// Lifts the limits that a stored solve has reached, so that it can go on. `more` is the time
    /// it gets in addition. It does not need one if it stops at a `target`, or after a number of
    /// `steps`, those before included. Without any of them, the target is that of its settings.
    pub fn go_on(&mut self, more: Option<f64>, target: Option<f64>, steps: Option<u64>) {
        let sampling = matches!(self.solver, Solver::Sampling(_));
        self.limits.target = match target {
            Some(target) => target,
            // Asked for more time or deals, it should not stop before because it is good already.
            None if sampling && (more.is_some() || steps.is_some()) => 0.0,
            None if sampling => self.config.solve.sampling_target,
            None => self.limits.target,
        };
        self.limits.steps = steps.unwrap_or(u64::MAX);
        self.limits.seconds = match more {
            Some(more) => self.seconds + more,
            None if sampling && steps.is_none() && self.limits.target == 0.0 => {
                self.seconds + self.config.solve.time.max(DEFAULT_SAMPLING_SECONDS)
            }
            None => f64::INFINITY,
        };
    }

    /// Seconds at which the target will have been reached, by what is known so far.
    pub fn expected_end(&self) -> Option<f64> {
        let target = Some(self.limits.target).filter(|&t| t > 0.0 && matches!(self.solver, Solver::Sampling(_)))?;
        let (at, found) = self.history.iter().rev().find_map(|p| Some((p.seconds, p.exploitability?)))?;
        Some(at * (found / target).max(1.0).powf(1.0 / POWER))
    }

    pub(crate) fn no_gains(&self) -> Gains {
        let none = Vec::new;
        Gains { steps: self.steps(), ev: none(), ev_error: none(), gain: none(), gain_error: none(), pot: Some(self.pot_worth()) }
    }

    /// Mean gain of the players in percent of the pot, on the safe side of its error.
    pub(crate) fn exploitability(&self, g: &Gains) -> f64 {
        let mean = g.gain.iter().map(|x| x.max(0.0)).sum::<f64>();
        let error = g.gain_error.iter().map(|x| x * x).sum::<f64>().sqrt();
        (mean + error) / g.gain.len() as f64 / self.pot_worth() * 100.0
    }

    /// Takes in what a check of the current strategies has found.
    pub fn note(&mut self, found: Found) {
        let (steps, value) = (self.steps(), self.exploitability(&found.gains));
        self.gains = Some(found.gains);
        self.seconds += found.seconds;
        if let Some(last) = self.history.last_mut().filter(|p| p.steps == steps) {
            (last.seconds, last.exploitability) = (self.seconds, Some(value));
        }
    }

    /// Finds out what deviating is worth. The sampling engine needs `time` for it.
    pub fn measure_gains(&self, time: Duration, stop: &(dyn Fn() -> bool + Sync)) -> Result<Gains, String> {
        let mut g = self.no_gains();
        let players = self.tree.rules.num_players;
        match &self.solver {
            Solver::Sampling(s) => {
                // Deviations are learned in a table like the two that the solver has. The limit on
                // solves is no help here: it cannot be raised any more for a stored one.
                room_to_test(s.table_bytes() as u64 / 2, free_memory(0))?;
                let mut responses = s.responses()?;
                for p in 0..players {
                    let start = Instant::now();
                    let share = time / players as u32;
                    s.train(&mut responses, p, u64::MAX, &|| start.elapsed() > share || stop());
                    g.add(s.test(&responses, p, &|d| d.deals >= 200_000, stop));
                }
            }
            exact => {
                let e = dispatch!(exact, e => e.evaluate(), _s => unreachable!());
                for p in 0..players {
                    let known = |mean: f64| Estimate { mean, error: 0.0 };
                    g.add(Deviation { ev: known(e.ev[p]), gain: known(e.best_response[p] - e.ev[p]), deals: 0 });
                }
            }
        }
        Ok(g)
    }

    /// Works for about as long as `slice`, or until `stop` says so or a limit is reached.
    pub fn advance(&mut self, slice: Duration, stop: &(dyn Fn() -> bool + Sync)) -> Option<Finish> {
        assert!(self.resumable, "only the strategies are left of this solve");
        let start = Instant::now();
        let before = self.seconds;
        let end = slice.as_secs_f64().min(self.limits.seconds - before);
        let steps = self.limits.steps;
        while self.reached().is_none() && start.elapsed().as_secs_f64() < end && !stop() {
            match &mut self.solver {
                Solver::Sampling(s) => {
                    let left = steps - s.deals();
                    let learned = s.run(left, &|| stop() || start.elapsed().as_secs_f64() >= end);
                    self.seconds = before + start.elapsed().as_secs_f64();
                    if self.steps() > steps - left {
                        self.remember(progress(self.seconds, self.steps(), &learned));
                    }
                }
                exact => {
                    dispatch!(exact, e => e.step(), _s => unreachable!());
                    self.seconds = before + start.elapsed().as_secs_f64();
                    if self.steps() >= self.next_check {
                        self.check();
                        self.seconds = before + start.elapsed().as_secs_f64();
                    }
                }
            }
        }
        self.reached()
    }

    /// Measures the average strategies as they are now.
    pub fn check(&mut self) {
        let (seconds, steps) = (self.seconds, self.steps());
        if self.result.as_ref().is_some_and(|r| r.steps == steps) {
            return;
        }
        let entry = match &self.solver {
            Solver::Sampling(s) => {
                let start = Instant::now();
                let ev = s.evaluate(u64::MAX, steps, &|| start.elapsed() > Duration::from_millis(1500));
                progress(seconds, steps, &ev)
            }
            exact => {
                let e = dispatch!(exact, e => e.evaluate(), _s => unreachable!());
                Progress {
                    seconds,
                    steps,
                    ev: e.ev.to_vec(),
                    error: vec![0.0; 2],
                    exploitability: Some(e.exploitability() / self.pot_worth() * 100.0),
                }
            }
        };
        self.result = Some(entry.clone());
        if entry.exploitability.is_some() {
            self.next_check = steps + (steps / 8).max(5);
            self.remember(entry);
        }
    }

    /// What the pot is worth at the start, in the unit of the payoffs. For prizes, that is
    /// roughly what winning it adds to a player's equity, in proportion to the chips.
    pub(crate) fn pot_worth(&self) -> f64 {
        let pot = self.starting_pot();
        if !self.payoffs.is_icm() {
            return pot;
        }
        let players = self.tree.rules.num_players;
        let chips: f64 = self.tree.rules.start_stacks[..players].iter().map(|&s| s as f64 / UNITS_PER_BB).sum();
        let equity: f64 = (0..players).map(|p| self.payoffs.baseline(p)).sum();
        equity / chips * pot
    }

    fn remember(&mut self, entry: Progress) {
        self.history.push(entry);
        if self.history.len() > MAX_HISTORY {
            self.history = thinned(&self.history);
        }
    }
}

/// Every second entry, standing for the one before it as well.
fn thinned(history: &[Progress]) -> Vec<Progress> {
    let mut before = 0;
    let pairs = history.chunks(2).map(|pair| {
        let last = pair.last().unwrap();
        let mut entry = last.clone();
        entry.exploitability = last.exploitability.or(pair[0].exploitability);
        // What was made while learning is a mean over the deals since the entry before. What the
        // exact engine knows is not, and has no error.
        if pair.len() == 2 && last.error.iter().any(|&e| e > 0.0) {
            let [a, b] = [pair[0].steps - before, last.steps - pair[0].steps].map(|n| n as f64 / (last.steps - before).max(1) as f64);
            for p in 0..entry.ev.len() {
                entry.ev[p] = a * pair[0].ev[p] + b * last.ev[p];
                entry.error[p] = (a * pair[0].error[p]).hypot(b * last.error[p]);
            }
        }
        before = last.steps;
        entry
    });
    pairs.collect()
}

fn progress(seconds: f64, steps: u64, ev: &[Estimate]) -> Progress {
    Progress {
        seconds,
        steps,
        ev: ev.iter().map(|e| e.mean).collect(),
        error: ev.iter().map(|e| e.error).collect(),
        exploitability: None,
    }
}

/// Engine and precision, as noted in files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Exact16,
    Exact32,
    Sampling,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thinning_keeps_the_means() {
        let entry = |steps, ev, error| Progress { seconds: steps as f64, steps, ev: vec![ev], error: vec![error], exploitability: None };
        let history = [entry(10, 1.0, 0.3), entry(40, 2.0, 0.4), entry(50, 7.0, 1.0)];
        let short = thinned(&history);
        assert_eq!(short.iter().map(|e| e.steps).collect::<Vec<_>>(), [40, 50]);
        // A quarter of the deals up to step 40 made 1, the others 2.
        assert!((short[0].ev[0] - 1.75).abs() < 1e-12 && (short[0].error[0] - 0.075f64.hypot(0.3)).abs() < 1e-12);
        assert_eq!(short[1].ev, [7.0]);
        let mut checked = history.clone();
        checked[0].exploitability = Some(3.0);
        let short = thinned(&checked);
        assert!((short[0].ev[0] - 1.75).abs() < 1e-12 && short[0].exploitability == Some(3.0));
        let exact = history.map(|e| Progress { exploitability: Some(1.0), error: vec![0.0], ..e });
        assert_eq!(thinned(&exact)[0].ev, [2.0]);
    }

    #[test]
    fn forecasts_tell_the_size_of_what_does_not_fit() {
        let forecast = |solve: &str, memory: f64| {
            let spot = "[spot]\nboard = \"Qs7h2dKc\"\npot = 6\nstacks = [50, 50]\nranges = [\"77+,ATs+\", \"22+,A2s+\"]\n";
            let setup = format!("{spot}[solve]\nmax_memory = {memory}\n{solve}\n");
            super::forecast(&Config::from_toml(&setup).unwrap(), 0).unwrap()
        };
        let plenty = forecast("engine = \"exact\"", 4.0);
        assert!(plenty.fits && plenty.engine.starts_with("exact"));
        let little = forecast("engine = \"exact\"", 1e-5);
        assert!(!little.fits && little.engine == "exact, 16-bit" && little.table_bytes > little.limit_bytes.unwrap());
        // The other engine takes over if it may.
        let auto = forecast("", 1e-3);
        assert!(auto.engine == "sampling" && auto.notes.len() == 1);
        // It needs a third table to find out how good it is.
        let checked = forecast("engine = \"sampling\"\nsampling_target = 1", 4.0);
        assert_eq!(checked.table_bytes, auto.table_bytes / 2 * 3);
    }

    #[test]
    fn compromises_are_explained() {
        let why = |solve: &str, chosen| {
            let spot = "[spot]\nboard = \"Qs7h2dKc\"\npot = 6\nstacks = [50, 50]\nranges = [\"77+,ATs+\", \"22+,A2s+\"]\n";
            super::compromise(&Config::from_toml(&format!("{spot}[solve]\n{solve}\n")).unwrap(), chosen).is_some()
        };
        assert!(why("", Kind::Sampling) && !why("engine = \"sampling\"", Kind::Sampling));
        assert!(why("target = 0.01", Kind::Exact16) && !why("target = 0.01\ncompress = true", Kind::Exact16));
        assert!(!why("", Kind::Exact16) && !why("target = 0.01", Kind::Exact32));
    }

    #[test]
    fn tests_need_room_for_another_table() {
        let test = |needed, free| super::room_to_test(needed, free);
        assert!(test(3 << 30, Some(4 << 30)).is_ok() && test(3 << 30, None).is_ok());
        assert!(test(3 << 30, Some(2 << 30)).unwrap_err().contains("up to 3.00 GiB"));
    }

    #[test]
    fn memory_that_is_given_back_counts_as_free() {
        let config = Config::from_toml("[game]\nstacks = [10, 10]\n[preflop]\nopen = \"allin\"\nlimp = \"none\"\n").unwrap();
        let Some(now) = super::memory_limit(&config, 0) else { return };
        // Other programs use more or less memory all the time, but not that much.
        assert!(super::memory_limit(&config, 1 << 50).unwrap() > now + (1 << 49));
        let held = std::hint::black_box(vec![1u8; 200 << 20]);
        assert!(super::held_memory() >= held.len() as u64);
    }
}
