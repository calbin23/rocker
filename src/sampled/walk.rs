//! Tree traversal of the sampling engine.
//!
//! One call to [`Walker::traverse`] updates one player ("the hero") against sampled cards and
//! sampled actions of everyone else (external sampling), but for *all* hands the hero could
//! hold at once. On a given street hands with the same information set play identically, so
//! the walk works on one value per information set, eight at a time:
//!
//! * downwards, `reach[g]`: probability that the hero, holding a hand of group `g`, plays to
//!   this node *from the start of the current street*;
//! * upwards, `value[g]`: payoff summed over the hands of the group, weighted by probability.
//!
//! Only where one street meets the next are values needed item by item (see [`Items`]), because
//! hands of one group part ways there. Each street therefore also produces the value of every
//! single item at its first node ([`Walker::item_values`]).
//!
//! Vectors cover just the groups that occur on the board of the current deal, so the work per
//! deal hardly depends on how many groups there are in total.

use super::deal::{CardModel, Deal, Items, Run};
use super::{Solver, StrategySource};
use crate::betting::{Action, MAX_PLAYERS, PREFLOP, RIVER};
use crate::cards::*;
use crate::rng::Rng;
use crate::simd::{F8, LANES};
use crate::table::{Racy, Table};
use crate::tree::NodeKind;

pub const MAX_ACTIONS: usize = 16;
pub const MAX_RUNS: usize = 16;
/// Ranks of up to eight opponents and the gaps around them.
const MAX_POSITIONS: usize = 2 * MAX_PLAYERS;

/// Calls a function with the number of actions as a constant, so that the usual cases compile
/// to straight-line code; 0 stands for any other number.
macro_rules! with_const {
    ($n:expr, $N:ident => $call:expr) => {
        match $n {
            2 => {
                const $N: usize = 2;
                $call
            }
            3 => {
                const $N: usize = 3;
                $call
            }
            4 => {
                const $N: usize = 4;
                $call
            }
            5 => {
                const $N: usize = 5;
                $call
            }
            _ => {
                const $N: usize = 0;
                $call
            }
        }
    };
}
pub(super) use with_const;

/// How the hero's hands compare with a set of opponents on one board.
#[derive(Default)]
struct View {
    street: u8,
    opponents: u16,
    run: usize,
    /// Even numbers from 2 up, weakest first. A hero hand at position `k` has rank `k + 1`:
    /// even positions lie between opponents, odd ones tie.
    ranks: [u8; MAX_PLAYERS],
    positions: usize,
    /// `[position][group]`: total weight of the hands there.
    weight: Vec<F8>,
    /// Entry of each item in arrays shaped like `weight`.
    index: Vec<u32>,
}

/// State of one street on the current path.
#[derive(Default)]
struct Frame {
    /// Players other than the hero who saw the start of the street.
    opponents: u16,
    /// What every item gets on later streets, seen from the start of this one.
    root: Vec<f32>,
    /// Payoffs that are the same for a whole group, times the reach of getting them.
    fixed: Vec<F8>,
    /// The same for showdowns: `[position][group]`, positions being those of `view`.
    shown: Vec<F8>,
    /// Set once a showdown was met on this street.
    view: Option<usize>,
}

/// What a traversal does besides computing values.
#[derive(Clone, Copy)]
pub struct Task<'a> {
    pub hero: StrategySource<'a>,
    pub others: StrategySource<'a>,
    /// Regrets of the hero to update.
    pub learn: Option<&'a Table<f32>>,
    /// Average strategies to update wherever another player acts.
    pub average: Option<&'a Table<f32>>,
    /// Weight of this deal in the regrets and in the average.
    pub weights: [f32; 2],
}

pub struct Walker<'a> {
    solver: &'a Solver,
    cards: &'a CardModel,
    pub deal: Deal,
    pub rng: Rng,
    pub task: Task<'a>,
    hero: usize,
    items: Items,
    /// First street for which values are also worked out item by item.
    by_item_from: u8,
    /// Vectors per row for the groups present, per street.
    len: [usize; 4],
    /// First group of the current board within a node's cells, per street.
    slices: [usize; 4],
    /// Information set of every player's sampled hand per street.
    groups: [[u16; MAX_PLAYERS]; 4],
    /// Dense ranks of all sampled hands per run, once known.
    ranks: Vec<Option<[u8; MAX_PLAYERS]>>,
    /// Total weight per group and street; empty until needed.
    mass: [Vec<F8>; 4],
    views: Vec<View>,
    num_views: usize,
    classes: ClassWeights,
    frames: [Frame; 4],
    /// Next step of the line that was played, and its node; the node does not exist if there is
    /// none or somebody has left the line.
    step: usize,
    expected: usize,
    /// What counts of everything that is learned after being steered here, see [`super::line`].
    scale: f32,
    /// How much more the current deal counts after a step of that line, and whether there was one.
    pub late: f32,
    after: bool,
    /// Stack of vectors for the recursion.
    arena: Vec<F8>,
    top: usize,
}

impl<'a> Walker<'a> {
    /// `cards` may start later than the solver's own card model, see [`CardModel::resume`].
    pub fn new(solver: &'a Solver, cards: &'a CardModel, task: Task<'a>) -> Walker<'a> {
        let runs = solver.options.runs.max(1);
        Walker {
            solver,
            cards,
            deal: Deal::new(runs),
            rng: Rng::new(0, 0),
            task,
            hero: 0,
            items: Items::default(),
            by_item_from: 0,
            len: [0; 4],
            slices: [0; 4],
            groups: [[0; MAX_PLAYERS]; 4],
            ranks: vec![None; runs],
            mass: Default::default(),
            views: Vec::new(),
            num_views: 0,
            classes: ClassWeights::default(),
            frames: Default::default(),
            step: 0,
            expected: usize::MAX,
            scale: 1.0,
            late: 1.0,
            after: false,
            arena: vec![F8::zero(); solver.arena_len],
            top: 0,
        }
    }

    /// Deals new cards for everyone.
    pub fn deal(&mut self, rng: Rng) {
        self.rng = rng;
        let model = self.cards;
        model.deal(&mut self.rng, &mut self.deal);
        self.items.list(model, &self.deal);
        for street in model.first_street as usize..=RIVER as usize {
            let grouping = &model.groupings[street];
            let board = self.deal.board(street as u8);
            self.len[street] = self.items.present[street].len().div_ceil(LANES);
            self.slices[street] = grouping.slice(board) * grouping.len();
            let lookup = grouping.on(board);
            for p in 0..model.num_players {
                self.groups[street][p] = lookup.get(self.deal.hands[p] as usize);
            }
        }
        self.ranks.fill(None);
        self.classes.share.clear();
    }

    fn begin(&mut self, hero: usize, id: usize) {
        self.scale = 1.0;
        self.after = false;
        self.go_to(self.solver.line.from(id));
        self.hero = hero;
        self.items.weigh(self.cards, &self.deal, hero);
        self.num_views = 0;
        self.mass.iter_mut().for_each(Vec::clear);
        self.classes.ready = false;
        self.top = 0;
    }

    /// Runs one traversal on the current deal and returns the hero's expected payoff.
    pub fn traverse(&mut self, hero: usize) -> f64 {
        self.begin(hero, 0);
        let others = self.solver.seated & !(1 << hero);
        // SAFETY: the arena is empty.
        let values = unsafe { self.group_values(0, others) };
        values.iter().fold(F8::zero(), |s, &v| s + v).to_array().iter().map(|&x| x as f64).sum()
    }

    /// Payoff of each group of the first street at node `id`, times the group's probability.
    ///
    /// # Safety
    /// Nothing else may be in use on the arena.
    unsafe fn group_values(&mut self, id: usize, alive: u16) -> &[F8] {
        let first = self.cards.first_street;
        self.by_item_from = first + 1;
        let len = self.len[first as usize];
        // SAFETY: the arena is sized for the deepest path (`Solver::arena_len`), so the
        // vectors handed out never overlap or run past its end.
        unsafe {
            let out = self.alloc(len);
            let reach = self.alloc(len);
            (0..len).for_each(|i| *reach.add(i) = F8::splat(1.0));
            self.walk(id, first, alive, reach, out);
            std::slice::from_raw_parts(out, len)
        }
    }

    /// Works out what each of the hero's hands expects from node `id` on and calls
    /// `emit(combo, probability, value)` for all of them. `folded` says that the hero has just
    /// folded; `alive` holds the other players still in.
    pub fn hand_values(&mut self, hero: usize, id: usize, alive: u16, folded: bool, mut emit: impl FnMut(u16, f32, f32)) {
        self.begin(hero, id);
        let street = self.cards.first_street;
        let mut by_item = vec![0.0; self.items.len()];
        if folded {
            by_item.fill(self.after_fold(id));
        } else if street == PREFLOP {
            // Before the flop, hands of a group differ in nothing but suits.
            // SAFETY: the arena is empty.
            let values: Vec<f32> = unsafe { self.group_values(id, alive) }.iter().flat_map(|v| v.to_array()).collect();
            self.need_mass(0);
            let mass: Vec<f32> = self.mass[0].iter().flat_map(|v| v.to_array()).collect();
            for (value, &g) in by_item.iter_mut().zip(&self.items.groups[0]) {
                *value = if mass[g as usize] > 0.0 { values[g as usize] / mass[g as usize] } else { 0.0 };
            }
        } else {
            self.by_item_from = street;
            // SAFETY: as in `group_values`; a later start needs less space.
            unsafe { self.play_street(id, street, alive) };
            self.item_values(street as usize, |i, value| by_item[i] = value);
        }
        self.items.for_each_hand(self.cards, hero, |c, item, w| {
            if w > 0.0 {
                emit(c, w, by_item[item as usize]);
            }
        });
    }

    #[inline(always)]
    unsafe fn alloc(&mut self, n: usize) -> *mut F8 {
        debug_assert!(self.top + n <= self.arena.len());
        let p = unsafe { self.arena.as_mut_ptr().add(self.top) };
        self.top += n;
        p
    }

    fn need_mass(&mut self, street: usize) {
        if self.mass[street].is_empty() {
            let mass = &mut self.mass[street];
            mass.resize(self.len[street], F8::zero());
            let cells: *mut f32 = mass.as_mut_ptr().cast();
            for (&g, &w) in self.items.groups[street].iter().zip(&self.items.weight) {
                // SAFETY: local groups are smaller than the row length they determine.
                unsafe { *cells.add(g as usize) += w };
            }
        }
    }

    /// Writes the hero's values at node `id` to `out` and adds what the frame needs to value
    /// single hands. `alive` holds the opponents still in.
    ///
    /// # Safety
    /// `reach` and `out` must point to one row of the street's length each.
    unsafe fn walk(&mut self, mut id: usize, street: u8, mut alive: u16, reach: *const F8, out: *mut F8) {
        let tree = &self.solver.tree;
        loop {
            let node = &tree.nodes[id];
            match node.kind {
                NodeKind::Decision if node.street != street => {
                    return unsafe { self.enter_street(id, street, alive, reach, out) };
                }
                NodeKind::Decision if node.player as usize == self.hero => {
                    return unsafe { self.act(id, street, alive, reach, out) };
                }
                NodeKind::Decision if id == self.expected => {
                    return unsafe { self.steer(id, street, alive, reach, out) };
                }
                NodeKind::Decision => {
                    let player = node.player;
                    id = self.sample(id);
                    alive &= !(((tree.actions[id] == Action::Fold) as u16) << player);
                }
                NodeKind::FoldOut => {
                    let payoff = self.payoff(node.index as usize, None);
                    return unsafe { self.settle_fixed(payoff, street, reach, out) };
                }
                NodeKind::Showdown => {
                    return unsafe { self.showdown(node.index as usize, street, alive, reach, out) };
                }
            }
        }
    }

    /// The hero's payoff at a terminal when everyone holds their sampled hand, on the board of
    /// a run if there is a showdown.
    fn payoff(&mut self, terminal: usize, run: Option<usize>) -> f32 {
        let s = self.solver;
        let ranks = run.map_or([0; MAX_PLAYERS], |run| {
            self.ranks[run].unwrap_or_else(|| {
                let strengths = self.strengths(run, !0);
                let ranks = strengths.map(|s| strengths.iter().filter(|&&t| t < s).count() as u8);
                self.ranks[run] = Some(ranks);
                ranks
            })
        });
        s.outcomes.get(&s.tree, &s.payoffs, terminal, &ranks)[self.hero]
    }

    /// Strength of the sampled hands of some players on the board of a run, 0 for the rest.
    fn strengths(&self, run: usize, players: u16) -> [u16; MAX_PLAYERS] {
        let wanted = |p: usize| p < self.cards.num_players && players >> p & 1 == 1;
        std::array::from_fn(|p| if wanted(p) { self.deal.runs[run].strength(self.deal.hands[p]) } else { 0 })
    }

    /// Chooses an action for a sampled opponent and returns the node it leads to.
    fn sample(&mut self, id: usize) -> usize {
        let node = &self.solver.tree.nodes[id];
        let sigma = self.opponent(id);
        node.first_child as usize + self.draw(&sigma[..node.num_actions as usize])
    }

    /// Information set of the sampled hand of the player to act.
    fn set_of(&self, id: usize) -> usize {
        let node = &self.solver.tree.nodes[id];
        self.slices[node.street as usize] + self.groups[node.street as usize][node.player as usize] as usize
    }

    /// Strategy of a sampled opponent, which is added to the average.
    #[inline(always)]
    fn opponent(&mut self, id: usize) -> [f32; MAX_ACTIONS] {
        let s = self.solver;
        let node = &s.tree.nodes[id];
        let n = node.num_actions as usize;
        let first = s.offsets[node.index as usize] as usize + self.set_of(id) * n;
        let mut sigma = [0.0f32; MAX_ACTIONS];
        // SAFETY: the cells belong to the node, and all threads use `Racy` to change them.
        unsafe {
            self.task.others.row(first, &mut sigma[..n]);
            if let Some(average) = self.task.average {
                let weight = self.weights()[1] * self.scale;
                for (a, &p) in sigma[..n].iter().enumerate() {
                    let cell = Racy::new(average.as_ptr().add(first + a));
                    cell.set(cell.get() + weight * p);
                }
            }
        }
        sigma
    }

    /// Draws one of the actions.
    #[inline(always)]
    fn draw(&mut self, sigma: &[f32]) -> usize {
        let mut u = self.rng.uniform();
        let mut choice = sigma.len() - 1;
        for (a, &p) in sigma.iter().enumerate() {
            if u < p {
                choice = a;
                break;
            }
            u -= p;
        }
        // Rounding may leave a sliver of probability for the last action even if it is never
        // played.
        while sigma[choice] <= 0.0 {
            choice -= 1;
        }
        choice
    }

    /// Sets the step of the played line that comes next.
    #[inline(always)]
    fn go_to(&mut self, step: usize) {
        self.step = step;
        self.expected = self.solver.line.node(step);
    }

    /// Weights of the current deal for what is learned at this point: for the regrets, and for
    /// the average strategies.
    #[inline(always)]
    fn weights(&self) -> [f32; 2] {
        let late = if self.after { self.late } else { 1.0 };
        self.task.weights.map(|w| w * late)
    }

    /// Chooses an action for a sampled opponent at the next step of the line that was played, and
    /// goes on along it if that is the one. Returns the node, and how much less than usual counts
    /// what comes after it: with `steered`, the step is taken more often than it should be.
    fn sample_on_line(&mut self, id: usize, steered: bool) -> (usize, f32) {
        let s = self.solver;
        let step = s.line.step(self.step);
        let set = self.set_of(id);
        let mut sigma = self.opponent(id);
        s.line.mix(self.step, set, &mut sigma[..step.actions]);
        let drawn = if steered { step.steered(&sigma[..step.actions]) } else { sigma };
        let choice = self.draw(&drawn[..step.actions]);
        if choice == step.taken {
            self.go_to(self.step + 1);
        }
        (s.tree.nodes[id].first_child as usize + choice, sigma[choice] / drawn[choice])
    }

    /// Goes on after a decision of another player on the line that was played.
    ///
    /// # Safety
    /// As for [`Self::walk`].
    unsafe fn steer(&mut self, id: usize, street: u8, alive: u16, reach: *const F8, out: *mut F8) {
        let s = self.solver;
        let (step, scale, after, bottom) = (self.step, self.scale, self.after, self.top);
        let (child, ratio) = self.sample_on_line(id, self.task.learn.is_some());
        self.after = true;
        let alive = alive & !(((s.tree.actions[child] == Action::Fold) as u16) << s.tree.nodes[id].player);
        let len = self.len[street as usize];
        let factor = F8::splat(ratio);
        self.scale *= ratio;
        unsafe {
            let scaled = self.alloc(len);
            (0..len).for_each(|i| *scaled.add(i) = *reach.add(i) * factor);
            self.walk(child, street, alive, scaled, out);
            (0..len).for_each(|i| *out.add(i) = *out.add(i) * factor);
        }
        (self.scale, self.after, self.top) = (scale, after, bottom);
        self.go_to(step);
    }

    /// Decision of the hero: tries every action.
    unsafe fn act(&mut self, id: usize, street: u8, alive: u16, reach: *const F8, out: *mut F8) {
        let s = self.solver;
        let node = &s.tree.nodes[id];
        let (st, n) = (street as usize, node.num_actions as usize);
        let len = self.len[st];
        let first = s.offsets[node.index as usize] as usize + self.slices[st] * n;
        let bottom = self.top;
        let (played, after) = ((id == self.expected).then_some(self.step), self.after);
        unsafe {
            let sigma = self.alloc(n * len);
            let values = self.alloc(n * len);
            let next = self.alloc(len);
            self.task.hero.rows(first, n, &self.items.present[st], len, sigma);
            let slips = played.map(|k| {
                let slips = self.alloc((n + 1) * len);
                s.line.slips(k, self.slices[st], &self.items.present[st], len, slips);
                slips
            });
            for a in 0..n {
                let child = node.first_child as usize + a;
                let (sigma, value) = (sigma.add(a * len), values.add(a * len));
                for i in 0..len {
                    *next.add(i) = *reach.add(i) * *sigma.add(i);
                }
                if let (Some(k), Some(slips)) = (played, slips) {
                    let kept = slips.add(n * len);
                    for i in 0..len {
                        *next.add(i) = (*next.add(i)).mul_add(*kept.add(i), *reach.add(i) * *slips.add(a * len + i));
                    }
                    self.go_to(if a == s.line.step(k).taken { k + 1 } else { k });
                    self.after = true;
                }
                if s.tree.actions[child] == Action::Fold {
                    let payoff = self.after_fold(child);
                    self.settle_fixed(payoff, street, next, value);
                } else {
                    self.walk(child, street, alive, next, value);
                }
            }
            for i in 0..len {
                let mut v = F8::zero();
                for a in 0..n {
                    v = (*values.add(a * len + i)).mul_add(*sigma.add(a * len + i), v);
                }
                *out.add(i) = v;
            }
            self.after = after;
            if let Some(regrets) = self.task.learn {
                let cells = regrets.as_ptr().add(first);
                let (values, out) = (values.cast::<f32>().cast_const(), out.cast::<f32>().cast_const());
                let whole = self.weights()[0];
                let (weight, floor) = (whole * self.scale, -s.floor * whole);
                let present = &self.items.present[st][..];
                with_const!(n, N => add_regrets::<N>(cells, n, present, len * LANES, values, out, weight, floor));
            }
            if let (Some(k), Some(slips)) = (played, slips) {
                self.go_to(k);
                // Not while a response to the average strategies is being trained.
                if self.task.average.is_some() {
                    self.need_mass(st);
                    let weight = self.task.weights[0] * self.late * self.scale;
                    let mass = self.mass[st].as_ptr().cast::<f32>();
                    s.line.learn(k, self.slices[st], &self.items.present[st], len * LANES, values.cast::<f32>(), mass, weight);
                }
                for i in 0..len {
                    let mut v = *out.add(i) * *slips.add(n * len + i);
                    for a in 0..n {
                        v = (*values.add(a * len + i)).mul_add(*slips.add(a * len + i), v);
                    }
                    *out.add(i) = v;
                }
            }
        }
        self.top = bottom;
    }

    /// The hero's payoff after folding, at node `id`. With prize money at stake they still
    /// care about the rest of the hand, so it is sampled to the end.
    fn after_fold(&mut self, mut id: usize) -> f32 {
        let s = self.solver;
        if s.payoffs.is_linear() {
            return self.payoff(s.some_terminal[id] as usize, None);
        }
        loop {
            let node = &s.tree.nodes[id];
            let terminal = node.index as usize;
            match node.kind {
                NodeKind::Decision if id == self.expected => id = self.sample_on_line(id, false).0,
                NodeKind::Decision => id = self.sample(id),
                NodeKind::FoldOut => return self.payoff(terminal, None),
                NodeKind::Showdown => {
                    let runs = s.runs(s.tree.terminals[terminal].street);
                    return (0..runs).map(|r| self.payoff(terminal, Some(r))).sum::<f32>() / runs as f32;
                }
            }
        }
    }

    /// A result that does not depend on the hero's hand.
    unsafe fn settle_fixed(&mut self, payoff: f32, street: u8, reach: *const F8, out: *mut F8) {
        let st = street as usize;
        self.need_mass(st);
        let payoff = F8::splat(payoff);
        unsafe {
            for (i, &m) in self.mass[st].iter().enumerate() {
                *out.add(i) = m * payoff;
            }
            if street >= self.by_item_from {
                for (i, f) in self.frames[st].fixed.iter_mut().enumerate() {
                    *f = (*reach.add(i)).mul_add(payoff, *f);
                }
            }
        }
    }

    unsafe fn showdown(&mut self, terminal: usize, street: u8, alive: u16, reach: *const F8, out: *mut F8) {
        let s = self.solver;
        let st = street as usize;
        let len = self.len[st];
        let by_item = street >= self.by_item_from;
        let (first_view, runs) = if by_item {
            // One view has to serve all showdowns of the street.
            if self.frames[st].view.is_none() {
                let v = self.view(street, self.frames[st].opponents, 1);
                self.frames[st].view = Some(v);
                self.frames[st].shown.clear();
                self.frames[st].shown.resize(self.views[v].weight.len(), F8::zero());
            }
            (self.frames[st].view.unwrap(), 1)
        } else {
            let runs = s.runs(s.tree.terminals[terminal].street);
            (self.view(street, alive, runs), runs)
        };
        unsafe {
            (0..len).for_each(|i| *out.add(i) = F8::zero());
            for view in &self.views[first_view..first_view + runs] {
                let mut ranks = view.ranks;
                for position in 0..view.positions {
                    ranks[self.hero] = position as u8 + 1;
                    let payoff = F8::splat(s.outcomes.get(&s.tree, &s.payoffs, terminal, &ranks)[self.hero]);
                    let weight = view.weight.as_ptr().add(position * len);
                    for i in 0..len {
                        *out.add(i) = (*weight.add(i)).mul_add(payoff, *out.add(i));
                    }
                    if by_item {
                        let shown = self.frames[st].shown.as_mut_ptr().add(position * len);
                        for i in 0..len {
                            *shown.add(i) = (*reach.add(i)).mul_add(payoff, *shown.add(i));
                        }
                    }
                }
            }
        }
    }

    /// First of `runs` consecutive views comparing the hero with `opponents`.
    fn view(&mut self, street: u8, opponents: u16, runs: usize) -> usize {
        let known = self.views[..self.num_views]
            .iter()
            .position(|v| v.street == street && v.opponents == opponents && v.run == 0);
        if let Some(v) = known {
            return v;
        }
        let first = self.num_views;
        for run in 0..runs {
            let strengths = self.strengths(run, opponents);
            if self.views.len() == self.num_views {
                self.views.push(View::default());
            }
            let view = &mut self.views[self.num_views];
            self.num_views += 1;
            let players = || (0..MAX_PLAYERS).filter(|&p| opponents >> p & 1 == 1);
            let mut levels: [u16; MAX_PLAYERS] = [u16::MAX; MAX_PLAYERS];
            let mut n = 0;
            for p in players() {
                if !levels[..n].contains(&strengths[p]) {
                    levels[n] = strengths[p];
                    n += 1;
                }
            }
            levels[..n].sort_unstable();
            view.ranks = [0; MAX_PLAYERS];
            for p in players() {
                view.ranks[p] = 2 * levels.iter().position(|&l| l == strengths[p]).unwrap() as u8 + 2;
            }
            (view.street, view.opponents, view.run) = (street, opponents, run);
            view.positions = 2 * n + 1;
            debug_assert!(view.positions <= MAX_POSITIONS);

            let row = self.len[street as usize] * LANES;
            view.weight.clear();
            view.weight.resize(view.positions * row / LANES, F8::zero());
            let weight: *mut f32 = view.weight.as_mut_ptr().cast();
            let levels = &levels[..n];
            let position = |x: u16| levels.iter().map(|&l| (x >= l) as usize + (x > l) as usize).sum::<usize>();
            view.index.clear();
            if street == PREFLOP {
                if !self.classes.ready {
                    self.classes.prepare(&self.items, self.cards, self.hero, &self.deal.runs);
                }
                // SAFETY: before the flop, local groups are the hand classes.
                self.classes.compare(&self.deal.runs[run], position, |position, class, w| unsafe {
                    *weight.add(position * row + class) += w
                });
                continue;
            }
            let groups = &self.items.groups[street as usize];
            for ((&x, &g), &w) in self.items.strength.iter().zip(groups).zip(&self.items.weight) {
                let entry = position(x) * row + g as usize;
                // SAFETY: positions and groups are within the bounds used above.
                unsafe { *weight.add(entry) += w };
                view.index.push(entry as u32);
            }
        }
        first
    }

    /// Plays on from node `id`, leaving all that [`Self::item_values`] needs in the street's
    /// frame.
    ///
    /// # Safety
    /// There must be room for two rows on the arena besides what the walk needs.
    unsafe fn play_street(&mut self, id: usize, street: u8, alive: u16) {
        let st = street as usize;
        let len = self.len[st];
        let frame = &mut self.frames[st];
        frame.opponents = alive;
        frame.view = None;
        frame.fixed.clear();
        frame.fixed.resize(len, F8::zero());
        frame.root.clear();
        frame.root.resize(self.items.len(), 0.0);
        let bottom = self.top;
        unsafe {
            let value = self.alloc(len);
            let ones = self.alloc(len);
            (0..len).for_each(|i| *ones.add(i) = F8::splat(1.0));
            self.walk(id, street, alive, ones, value);
            self.top = bottom;

        }
    }

    /// Finishes the values of all items on a street (later streets have added their part to
    /// `root` already) and passes each to `emit` with the item's number.
    #[inline(always)]
    fn item_values(&self, street: usize, mut emit: impl FnMut(usize, f32)) {
        let frame = &self.frames[street];
        let groups = &self.items.groups[street][..];
        let fixed = frame.fixed.as_ptr().cast::<f32>();
        // SAFETY: groups and view entries lie within the rows they were made for.
        unsafe {
            match frame.view {
                Some(view) => {
                    let shown = frame.shown.as_ptr().cast::<f32>();
                    let index = &self.views[view].index[..];
                    for (i, ((&g, &at), &root)) in groups.iter().zip(index).zip(&frame.root).enumerate() {
                        emit(i, root + *fixed.add(g as usize) + *shown.add(at as usize));
                    }
                }
                None => {
                    for (i, (&g, &root)) in groups.iter().zip(&frame.root).enumerate() {
                        emit(i, root + *fixed.add(g as usize));
                    }
                }
            }
        }
    }

    /// Plays the next street from node `id` and folds its result into the current one.
    unsafe fn enter_street(&mut self, id: usize, from: u8, alive: u16, reach: *const F8, out: *mut F8) {
        let street = self.solver.tree.nodes[id].street;
        let fr = from as usize;
        unsafe {
            self.play_street(id, street, alive);
            // Regroup by the information sets of the street before.
            (0..self.len[fr]).for_each(|i| *out.add(i) = F8::zero());
            let (out, reach) = (out.cast::<f32>(), reach.cast::<f32>());
            let up = self.frames[fr].root.as_mut_ptr();
            let groups = &self.items.groups[fr][..];
            let weights = &self.items.weight[..];
            // SAFETY: there is one group and weight per item, and `up` holds as many values.
            if from >= self.by_item_from {
                self.item_values(street as usize, |i, value| {
                    let g = *groups.get_unchecked(i) as usize;
                    *out.add(g) += *weights.get_unchecked(i) * value;
                    *up.add(i) += *reach.add(g) * value;
                });
            } else {
                self.item_values(street as usize, |i, value| {
                    *out.add(*groups.get_unchecked(i) as usize) += *weights.get_unchecked(i) * value;
                });
            }
        }
    }
}

/// Adds `(value - mean) * weight` to the regrets of every group present, but not below
/// `floor`. `N` is the number of actions `n`, or 0 if it is only known at run time.
///
/// # Safety
/// `cells` must hold `n` values for every group, `values` `n` rows of `row` values and `means`
/// one such row, with at least `present.len()` values per row.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
unsafe fn add_regrets<const N: usize>(
    cells: *mut f32,
    n: usize,
    present: &[u16],
    row: usize,
    values: *const f32,
    means: *const f32,
    weight: f32,
    floor: f32,
) {
    let n = if N == 0 { n } else { N };
    for (k, &g) in present.iter().enumerate() {
        unsafe {
            let cells = cells.add(g as usize * n);
            let mean = *means.add(k);
            for a in 0..n {
                let cell = Racy::new(cells.add(a));
                cell.set((cell.get() + (*values.add(a * row + k) - mean) * weight).max(floor));
            }
        }
    }
}

/// How the hero's starting hands compare with others when all cards come out before the flop.
/// Hands of a class only differ if they make a flush or clash with the board, so most of the
/// work is done for whole classes.
struct ClassWeights {
    /// One over the number of runs in which each combo is possible; zero if it clashes with
    /// the first. Empty until needed for the current deal.
    share: Vec<f32>,
    /// Whether the rest describes the current player.
    ready: bool,
    /// Probability of each combo times its share.
    combo: Box<[f32; NUM_COMBOS]>,
    /// Sums of these over each class.
    class: [f32; NUM_CLASSES],
}

impl Default for ClassWeights {
    fn default() -> Self {
        ClassWeights { share: Vec::new(), ready: false, combo: Box::new([0.0; NUM_COMBOS]), class: [0.0; NUM_CLASSES] }
    }
}

impl ClassWeights {
    fn prepare(&mut self, items: &Items, cards: &CardModel, hero: usize, runs: &[Run]) {
        if self.share.is_empty() {
            self.share.extend(COMBO_MASKS.iter().map(|m| {
                let possible = runs.iter().map(|r| (r.mask & m == 0) as usize).sum::<usize>();
                SHARES[possible % SHARES.len()] * (runs[0].mask & m == 0) as u8 as f32
            }));
        }
        self.ready = true;
        let range = &cards.ranges[hero];
        // Uniform ranges count hands no matter how large their common weight is.
        let scale = if cards.is_uniform(hero) { items.scale / range[items.combos[0] as usize] } else { items.scale };
        for ((w, &share), &r) in self.combo.iter_mut().zip(&self.share).zip(range.iter()) {
            *w = share * r * scale;
        }
        let mut dead = items.dead;
        while dead != 0 {
            WITH_CARD[dead.trailing_zeros() as usize].iter().for_each(|&c| self.combo[c as usize] = 0.0);
            dead &= dead - 1;
        }
        for (sum, class) in self.class.iter_mut().zip(CLASS_STARTS.windows(2)) {
            let hands = &BY_CLASS[class[0] as usize..class[1] as usize];
            *sum = hands.iter().map(|&c| self.combo[c as usize]).sum();
        }
    }

    /// Calls `add(position, class, weight)` so that the weights add up to those of all hands
    /// that are possible on the board of a run. `position` turns a strength into a position.
    #[inline(always)]
    fn compare(&self, run: &Run, position: impl Fn(u16) -> usize, mut add: impl FnMut(usize, usize, f32)) {
        let mut class = self.class;
        // Take out hands that clash with the board, those made of two of its cards just once.
        for (i, &a) in run.board.iter().enumerate() {
            for &c in &WITH_CARD[a.0 as usize] {
                class[COMBO_CLASS[c as usize] as usize] -= self.combo[c as usize];
            }
            for &b in &run.board[..i] {
                let c = combo_index(a, b);
                class[COMBO_CLASS[c] as usize] += self.combo[c];
            }
        }
        let by_ranks = run.eval.by_ranks();
        let mut positions = [0; NUM_CLASSES];
        for hi in 0..13 {
            for lo in 0..=hi {
                let p = position(by_ranks[hi][lo]);
                (positions[hi * 13 + lo], positions[lo * 13 + hi]) = (p, p);
            }
        }
        for (k, (&w, &p)) in class.iter().zip(&positions).enumerate() {
            add(p, k, w);
        }
        // Move flushes to where they belong.
        run.eval.for_each_flush(|c, strength| {
            let (k, w) = (COMBO_CLASS[c] as usize, self.combo[c]);
            if run.mask & COMBO_MASKS[c] == 0 {
                add(positions[k], k, -w);
                add(position(strength), k, w);
            }
        });
    }
}

/// `1 / n`
const SHARES: [f32; MAX_RUNS + 1] = {
    let mut s = [0.0; MAX_RUNS + 1];
    let mut n = 1;
    while n <= MAX_RUNS {
        s[n] = 1.0 / n as f32;
        n += 1;
    }
    s
};
