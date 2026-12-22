//! Traversal of the exact solver: one pass computes counterfactual values for one player's
//! whole range and, when training, updates that player's tables.
//!
//! Each street subtree is handled in three steps. The *forward* step multiplies the
//! opponent's reach down to every leaf, one block of hands at a time. The *leaf* step values
//! terminals (eight betting lines at a time, see [`showdown`]) and recurses into later
//! streets. The *backward* step carries values up, again block by block, so all intermediate
//! values of a subtree stay in the L1 cache.

use super::layout::*;
use crate::betting::RIVER;
use crate::cards::NUM_CARDS;
use crate::simd::{BLOCK, Block, Cell, F8, LANES, TINY, WIDE};
use crate::table::Table;
use rayon::prelude::*;
use std::sync::Mutex;

/// Scale of the stored regrets of one subtree and board.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct Meta {
    /// True regret = stored value * scale. Zero until first written.
    pub scale: f32,
    /// Upper bound on the magnitude of the true regrets.
    pub bound: f32,
    /// Iteration of the last update; discounts since then are still to be applied.
    pub updated: u32,
}

// SAFETY: three numbers of four bytes each.
unsafe impl crate::table::Plain for Meta {}

pub struct Tables<C> {
    pub regrets: [Table<C>; 2],
    /// Reach-weighted sums of past strategies.
    pub sums: [Table<C>; 2],
    pub meta: [Table<Meta>; 2],
}

impl<C: Cell> Tables<C> {
    pub fn new(layout: &Layout) -> Result<Tables<C>, String> {
        let cells = |p: usize| Table::zeroed(layout.num_cells[p], true);
        Ok(Tables {
            regrets: [cells(0)?, cells(1)?],
            sums: [cells(0)?, cells(1)?],
            meta: [Table::zeroed(layout.num_meta, false)?, Table::zeroed(layout.num_meta, false)?],
        })
    }
}

/// Multipliers applied to old table entries.
#[derive(Clone, Copy, Debug)]
pub struct Discount {
    /// For positive and negative regrets.
    pub positive: f32,
    pub negative: f32,
    /// For strategy sums.
    pub sums: f32,
}

/// All discounts from the first iteration up to some later one.
#[derive(Clone, Copy, Default)]
pub struct Elapsed {
    /// Sums of the logarithms of the discounts (positive regrets, negative regrets, strategy
    /// sums).
    pub logs: [f64; 3],
    /// Sum over all iterations of one over the product of the discounts of strategy sums so far.
    pub weight: f64,
}

/// How the tables change in one training pass.
#[derive(Clone, Copy)]
pub struct Update<'a> {
    pub iteration: u32,
    /// What applies up to each iteration, starting with nothing for iteration 0.
    pub elapsed: &'a [Elapsed],
    /// Never let regrets drop below zero (regret matching+).
    pub clip: bool,
    /// Share of the time that the opponent acts at random, see [`super::tremble`].
    pub tremble: f32,
}

impl Update<'_> {
    /// Combined discount for the iterations after `since`.
    fn discount(&self, since: u32) -> Discount {
        let (from, to) = (&self.elapsed[since as usize], &self.elapsed[self.iteration as usize]);
        let factor = |k: usize| (to.logs[k] - from.logs[k]).exp() as f32;
        Discount { positive: factor(0), negative: factor(1), sums: factor(2) }
    }

    /// Weight of this iteration's strategy in the average if the last update was `since`. The
    /// strategy has not changed in the iterations that were skipped, so it stands for them too.
    fn share(&self, since: u32) -> f32 {
        let skipped = self.elapsed[self.iteration as usize - 1].weight - self.elapsed[since as usize].weight;
        (1.0 + skipped * self.elapsed[self.iteration as usize].logs[2].exp()) as f32
    }
}

#[derive(Clone, Copy)]
pub enum Mode<'a> {
    /// Play the current strategies and update the tables of the player being evaluated.
    Train(Update<'a>),
    /// Play the average strategies; also compute the player's best response.
    Evaluate,
}

/// Buffers for one street of the traversal. Hand vectors hold one extra block whose first
/// element stands for "no such hand".
pub struct Workspace {
    /// Blocks per hand vector, including the extra one.
    stride: usize,
    /// Rows per lane group (one row per hand, one lane per betting line).
    rows: usize,
    pub reach: Vec<Block>,
    pub own: Vec<Block>,
    /// Values under the played strategy, and best-response values when evaluating.
    pub out: [Vec<Block>; 2],
    lane_reach: Vec<F8>,
    strength: Vec<F8>,
    ties: Vec<F8>,
    total: Vec<F8>,
    /// Running sums over all opponent hands, then those per card (see [`Query`]).
    running: Vec<F8>,
    leaf_reach: Vec<Block>,
    leaf_own: Vec<Block>,
    leaf_out: [Vec<Block>; 2],
    seqs: Vec<Block>,
    sigma: Vec<Block>,
    values: [Vec<Block>; 2],
    /// Terminal results of one block of hands: total, strength, ties per lane group.
    by_lane: Vec<Block>,
}

impl Workspace {
    /// One workspace per street from `first` to the river.
    pub fn for_streets(layout: &Layout, first: u8) -> Vec<Workspace> {
        // All-in runouts carry their lanes through every later street.
        let mut groups = 1;
        (first..=RIVER)
            .map(|street| {
                let trees = || layout.trees.iter().filter(move |t| t.street == street);
                let pad = layout.levels[street as usize - 1].iter().flat_map(|l| l.pad).max().unwrap_or(0);
                let stride = pad / BLOCK + 1;
                let rows = pad + LANES;
                let here = trees().flat_map(|t| &t.lanes).map(|l| l.seqs.len().div_ceil(LANES)).max().unwrap_or(0);
                groups = groups.max(here);
                let leaves = trees().map(|t| t.continuations.len()).max().unwrap_or(0);
                let seqs = trees().flat_map(|t| t.num_seqs).max().unwrap_or(1);
                let values = trees().map(|t| t.nodes.len() + t.leaves.len()).max().unwrap_or(1);
                let blocks = |n: usize| vec![Block::zero(); n];
                let lines = || vec![F8::zero(); groups * rows];
                Workspace {
                    stride,
                    rows,
                    reach: blocks(stride),
                    own: blocks(stride),
                    out: [blocks(stride), blocks(stride)],
                    lane_reach: lines(),
                    strength: lines(),
                    ties: lines(),
                    total: lines(),
                    running: vec![F8::zero(); if street == RIVER { running_rows(pad) } else { 0 }],
                    leaf_reach: blocks(leaves * stride),
                    leaf_own: blocks(leaves * stride),
                    leaf_out: [blocks(leaves * stride), blocks(leaves * stride)],
                    seqs: blocks(seqs),
                    sigma: blocks(seqs),
                    values: [blocks(values), blocks(values)],
                    by_lane: blocks(here * 3 * LANES),
                }
            })
            .collect()
    }
}

/// Values of every action at one decision node, collected during an evaluation pass.
pub struct Probe {
    pub node: usize,
    /// `[action][hand vector]` under the average strategies.
    pub actions: Vec<Vec<Block>>,
}

pub struct Pass<'a, C> {
    pub layout: &'a Layout,
    pub tables: &'a Tables<C>,
    pub hero: usize,
    pub mode: Mode<'a>,
    /// Whether a tie is worth the mean of winning and losing (true without ICM).
    pub linear: bool,
}

/// `dst[i] = src[map[i]]`, zeroing the "no such hand" block. Returns the sum.
///
/// # Safety
/// `src` must cover the indices in `map` and `dst` must hold a block more than `map`.
unsafe fn gather(map: &[u16], src: *const f32, dst: *mut f32) -> f32 {
    let mut sum = 0.0;
    unsafe {
        for (i, &m) in map.iter().enumerate() {
            let v = *src.add(m as usize);
            *dst.add(i) = v;
            sum += v;
        }
        Block::zero().store(dst.add(map.len()));
    }
    sum
}

/// `dst[map[i]] += factor * src[i]` for every map.
///
/// # Safety
/// `dst` must cover the indices in the maps and `src` their length.
unsafe fn scatter(maps: &[Vec<u16>], src: *const f32, dst: *mut f32, factor: f32) {
    for map in maps {
        for (i, &m) in map.iter().enumerate() {
            unsafe { *dst.add(m as usize) += factor * *src.add(i) };
        }
    }
}

/// Replaces the values of symmetric hands by their mean, making them bitwise equal.
///
/// # Safety
/// `values` must cover the indices in `orbits`.
unsafe fn symmetrize(orbits: &[Vec<u16>], values: *mut f32) {
    for orbit in orbits {
        unsafe {
            let sum: f32 = orbit.iter().map(|&i| *values.add(i as usize)).sum();
            let mean = sum / orbit.len() as f32;
            orbit.iter().for_each(|&i| *values.add(i as usize) = mean);
        }
    }
}

/// Row versions of the above: one row of eight betting lines per hand.
///
/// # Safety
/// As for [`gather`], in rows; `dst` needs one row more than `map` has entries.
unsafe fn gather_rows(map: &[u16], src: *const F8, dst: *mut F8) {
    unsafe {
        for (i, &m) in map.iter().enumerate() {
            *dst.add(i) = *src.add(m as usize);
        }
        *dst.add(map.len()) = F8::zero();
    }
}

/// # Safety
/// As for [`symmetrize`], in rows.
unsafe fn symmetrize_rows(orbits: &[Vec<u16>], rows: *mut F8) {
    for orbit in orbits {
        unsafe {
            let sum = orbit.iter().fold(F8::zero(), |s, &i| s + *rows.add(i as usize));
            let mean = sum / F8::splat(orbit.len() as f32);
            orbit.iter().for_each(|&i| *rows.add(i as usize) = mean);
        }
    }
}

/// # Safety
/// As for [`scatter`], in rows.
unsafe fn scatter_rows(maps: &[Vec<u16>], src: *const F8, dst: *mut F8, factor: F8) {
    for map in maps {
        for (i, &m) in map.iter().enumerate() {
            unsafe {
                let d = dst.add(m as usize);
                *d = (*src.add(i)).mul_add(factor, *d);
            }
        }
    }
}

/// Rows needed by [`showdown`] for its running sums over at most `hands` opponent hands.
pub fn running_rows(hands: usize) -> usize {
    (hands + 1) + (2 * hands + NUM_CARDS)
}

/// For every hand of player `p` and each of eight betting lines, computes
/// `strength` = reach it beats + reach it does not lose to, `ties`, and `total` = reach of
/// all compatible opponent hands.
///
/// A hand blocks everything that shares a card with it, so "compatible reach" is the sum over
/// all hands minus the sums over the hands holding either card, plus the identical hand, which
/// was subtracted twice. All sums are read off running totals at precomputed rows, so there
/// are no data-dependent branches.
///
/// # Safety
/// `reach` must hold the opponent's padded hand count plus one rows, the last one zero; the
/// outputs one row per hand of `p`, rounded up to whole blocks; and `running` the rows given by
/// [`running_rows`]. `level` must be a river.
unsafe fn showdown<const TIES: bool>(
    level: &Level,
    p: usize,
    reach: *const F8,
    [strength, ties, total, running]: [*mut F8; 4],
) {
    /// Finds a row from an index scaled by [`ROW_SCALE`].
    #[inline(always)]
    fn row(base: *mut F8, index: u64) -> *mut F8 {
        base.cast::<u64>().wrapping_add(index as u16 as usize).cast()
    }
    const { assert!(size_of::<F8>() == ROW_SCALE * size_of::<u64>()) };
    let m = &level.matchups[p];
    let same = &level.same[p][..];
    // SAFETY: `Matchup` only holds rows within the bounds given above.
    unsafe {
        let all = running;
        let by_card = running.add(m.slots.len() + 1);
        for &start in &m.starts {
            *row(by_card, start as u64) = F8::zero();
        }
        let mut sum = F8::zero();
        *all = sum;
        for (j, &[a, b]) in m.slots.iter().enumerate() {
            let r = *reach.add(j);
            sum += r;
            *all.add(j + 1) = sum;
            for slot in [a, b] {
                let slot = row(by_card, slot as u64);
                *slot = *slot.sub(1) + r;
            }
        }
        for (i, q) in m.queries.iter().enumerate() {
            // Two loads instead of eight for the indices.
            let [x, y] = (q as *const Query).cast::<[u64; 2]>().read();
            let twin = *reach.add(*same.get_unchecked(i) as usize);
            let weaker = *row(all, x) - *row(by_card, x >> 32) - *row(by_card, x >> 48);
            let not_stronger = *row(all, x >> 16) - *row(by_card, y) - *row(by_card, y >> 16) + twin;
            *strength.add(i) = weaker + not_stronger;
            if TIES {
                *ties.add(i) = not_stronger - weaker;
            }
            *total.add(i) = sum - *row(by_card, y >> 32) - *row(by_card, y >> 48) + twin;
        }
        for i in m.queries.len()..level.pad[p] {
            *strength.add(i) = F8::zero();
            *total.add(i) = F8::zero();
            if TIES {
                *ties.add(i) = F8::zero();
            }
        }
    }
}

/// The `total` part of [`showdown`] on its own, for lines that end with a fold.
///
/// # Safety
/// As for [`showdown`], but for any street.
unsafe fn totals(level: &Level, p: usize, reach: *const F8, total: *mut F8) {
    let mut sum = F8::zero();
    let mut by_card = [F8::zero(); NUM_CARDS];
    let by_card = by_card.as_mut_ptr();
    // SAFETY: card offsets are `card * size_of::<F8>()` with `card < 52`.
    unsafe {
        for (j, &[a, b]) in level.cards[1 - p].iter().enumerate() {
            let r = *reach.add(j);
            sum += r;
            *by_card.byte_add(a as usize) += r;
            *by_card.byte_add(b as usize) += r;
        }
        for (i, (&[a, b], &twin)) in level.cards[p].iter().zip(&level.same[p]).enumerate() {
            let blocked = *by_card.byte_add(a as usize) + *by_card.byte_add(b as usize);
            *total.add(i) = sum - blocked + *reach.add(twin as usize);
        }
        for i in level.cards[p].len()..level.pad[p] {
            *total.add(i) = F8::zero();
        }
    }
}

/// Regret matching (or normalisation of strategy sums) for one block of hands.
///
/// # Safety
/// `cells` must hold `n` blocks of cells and `out` `n` blocks, with `1 <= n <= MAX_ACTIONS`.
#[inline(always)]
pub unsafe fn normalize<C: Cell>(cells: *const C, n: usize, out: *mut Block) {
    unsafe {
        let mut sum = Block::zero();
        for a in 0..n {
            let v = Block::load(cells.add(a * BLOCK)).max(Block::zero());
            *out.add(a) = v;
            sum += v;
        }
        let inverse = Block::splat(1.0) / sum;
        let uniform = Block::splat(1.0 / n as f32);
        let usable = sum - Block::splat(TINY);
        for a in 0..n {
            *out.add(a) = usable.if_positive(*out.add(a) * inverse, uniform);
        }
    }
}

impl<C: Cell> Pass<'_, C> {
    fn evaluating(&self) -> bool {
        matches!(self.mode, Mode::Evaluate)
    }

    /// Strategy source of a player: regrets while training, average strategy otherwise.
    fn strategy_table(&self, player: usize) -> &Table<C> {
        if self.evaluating() { &self.tables.sums[player] } else { &self.tables.regrets[player] }
    }

    /// [`showdown`] for the hero, with ties only if they matter.
    #[inline(always)]
    unsafe fn showdown(&self, lv: &Level, reach: *const F8, out: [*mut F8; 4]) {
        unsafe {
            if self.linear {
                showdown::<false>(lv, self.hero, reach, out);
            } else {
                showdown::<true>(lv, self.hero, reach, out);
            }
        }
    }

    /// Values `ws[0].reach`/`ws[0].own` on the given subtree and board into `ws[0].out`.
    /// With `parallel`, runouts are distributed over the current thread pool.
    ///
    /// # Safety
    /// No other pass may touch the hero's tables for this subtree and board or anything
    /// after them, nor write the opponent's, while this runs. `ws` must come from
    /// [`Workspace::for_streets`] for this street.
    pub unsafe fn run(
        &self,
        tree: usize,
        level: usize,
        ws: &mut [Workspace],
        parallel: Option<&[Mutex<Vec<Workspace>>]>,
        probe: Option<&mut Probe>,
    ) {
        let t = &self.layout.trees[tree];
        let lv = self.layout.level(t.street, level);
        let (hero, opp) = (self.hero, 1 - self.hero);
        let (here, deeper) = ws.split_first_mut().unwrap();
        let outputs = if self.evaluating() { 2 } else { 1 };

        let reach_sum = here.reach[..lv.pad[opp] / BLOCK].iter().fold(Block::zero(), |s, &v| s + v).sum();
        if reach_sum <= 0.0 && probe.is_none() {
            // The opponent never gets here, so all counterfactual values and regrets are zero.
            // Discounts and the average strategy are caught up on the next visit.
            for out in &mut here.out[..outputs] {
                out.fill(Block::zero());
            }
            return;
        }

        // SAFETY: buffer sizes come from `Workspace::for_streets`, cell offsets from the layout,
        // and the caller guarantees exclusive access to the tables.
        unsafe {
            self.forward(t, lv, here);
            let lanes = &t.lanes[hero];
            let groups = lanes.seqs.len().div_ceil(LANES);
            let showdown_groups = lanes.num_showdown.div_ceil(LANES);
            for g in 0..groups {
                let at = g * here.rows;
                let reach = here.lane_reach.as_ptr().add(at);
                let total = here.total.as_mut_ptr().add(at);
                if t.street == RIVER && g < showdown_groups {
                    let (s, d) = (here.strength.as_mut_ptr().add(at), here.ties.as_mut_ptr().add(at));
                    self.showdown(lv, reach, [s, d, total, here.running.as_mut_ptr()]);
                } else {
                    totals(lv, hero, reach, total);
                }
            }
            if t.street != RIVER {
                for k in 0..t.continuations.len() {
                    for out in &mut here.leaf_out[..outputs] {
                        out[k * here.stride..(k + 1) * here.stride].fill(Block::zero());
                    }
                }
                for g in 0..showdown_groups {
                    let rows = g * here.rows..(g + 1) * here.rows;
                    here.strength[rows.clone()].fill(F8::zero());
                    here.ties[rows].fill(F8::zero());
                }
                match parallel {
                    Some(pool) => self.leaves_parallel(t, lv, here, showdown_groups, pool),
                    None => {
                        for child in &lv.children {
                            self.leaves_of_child(t, child, here, deeper, showdown_groups);
                        }
                    }
                }
                let orbits = &lv.orbits[hero][..];
                for out in &mut here.leaf_out[..outputs] {
                    for k in 0..t.continuations.len() {
                        symmetrize(orbits, out.as_mut_ptr().add(k * here.stride).cast());
                    }
                }
                for g in 0..groups {
                    symmetrize_rows(orbits, here.total.as_mut_ptr().add(g * here.rows));
                    if g < showdown_groups {
                        symmetrize_rows(orbits, here.strength.as_mut_ptr().add(g * here.rows));
                        symmetrize_rows(orbits, here.ties.as_mut_ptr().add(g * here.rows));
                    }
                }
            }
            match self.mode {
                Mode::Train(update) => self.backward_train(t, lv, level, here, &update, reach_sum),
                Mode::Evaluate => self.backward_evaluate(t, lv, here, probe),
            }
        }
    }

    /// Opponent reach at every terminal line and at every continuation, plus the hero's own
    /// reach at continuations (needed to weight the hero's average strategy).
    unsafe fn forward(&self, t: &StreetTree, lv: &Level, ws: &mut Workspace) {
        let opp = 1 - self.hero;
        let lanes = &t.lanes[self.hero];
        unsafe {
            let seqs = ws.seqs.as_mut_ptr();
            let cells = self.strategy_table(opp).as_ptr().add(self.layout.cell_offset(t, lv, opp));
            for block in 0..lv.pad[opp] / BLOCK {
                self.sequence_reach(t, opp, cells, block, ws.reach[block], seqs);
                for (g, group) in lanes.seqs.chunks(LANES).enumerate() {
                    for w in 0..WIDE {
                        let mut by_lane = [F8::zero(); LANES];
                        for (lane, &s) in by_lane.iter_mut().zip(group) {
                            *lane = (*seqs.add(s)).0[w];
                        }
                        let rows = ws.lane_reach.as_mut_ptr().add(g * ws.rows + block * BLOCK + w * LANES);
                        for (i, row) in F8::transpose(by_lane).into_iter().enumerate() {
                            *rows.add(i) = row;
                        }
                    }
                }
                for (k, &(leaf, _)) in t.continuations.iter().enumerate() {
                    ws.leaf_reach[k * ws.stride + block] = *seqs.add(t.leaves[leaf].seq[opp]);
                }
            }
            for g in 0..lanes.seqs.len().div_ceil(LANES) {
                ws.lane_reach[g * ws.rows + lv.pad[opp]] = F8::zero();
            }
            for k in 0..t.continuations.len() {
                ws.leaf_reach[k * ws.stride + lv.pad[opp] / BLOCK] = Block::zero();
            }

            if !t.continuations.is_empty() && !self.evaluating() {
                let cells = self.strategy_table(self.hero).as_ptr().add(self.layout.cell_offset(t, lv, self.hero));
                for block in 0..lv.pad[self.hero] / BLOCK {
                    self.sequence_reach(t, self.hero, cells, block, ws.own[block], seqs);
                    for (k, &(leaf, _)) in t.continuations.iter().enumerate() {
                        ws.leaf_own[k * ws.stride + block] = *seqs.add(t.leaves[leaf].seq[self.hero]);
                    }
                }
                for k in 0..t.continuations.len() {
                    ws.leaf_own[k * ws.stride + lv.pad[self.hero] / BLOCK] = Block::zero();
                }
            }
        }
    }

    /// Reach of every sequence of `player` for one block of hands.
    #[inline(always)]
    unsafe fn sequence_reach(&self, t: &StreetTree, player: usize, cells: *const C, block: usize, root: Block, seqs: *mut Block) {
        let tremble = match self.mode {
            Mode::Train(update) if player != self.hero => update.tremble,
            _ => 0.0,
        };
        let steady = Block::splat(1.0 - tremble);
        unsafe {
            let cells = cells.add(block * t.cells_per_hand(player) * BLOCK);
            *seqs = root;
            for &n in &t.nodes_of[player] {
                let node = t.nodes.get_unchecked(n);
                let reach = *seqs.add(node.parent_seq[player]);
                normalize(cells.add((node.first_seq - 1) * BLOCK), node.num_actions, seqs.add(node.first_seq));
                let random = Block::splat(tremble / node.num_actions as f32);
                for a in 0..node.num_actions {
                    let s = seqs.add(node.first_seq + a);
                    *s = (*s).mul_add(steady, random) * reach;
                }
            }
        }
    }

    /// Adds the contribution of one next card to the leaf values of `ws`.
    unsafe fn leaves_of_child(
        &self,
        t: &StreetTree,
        child: &ChanceChild,
        ws: &mut Workspace,
        deeper: &mut [Workspace],
        showdown_groups: usize,
    ) {
        let factor = 1.0 / Layout::cards_to_come(t.street);
        unsafe {
            for k in 0..t.continuations.len() {
                self.continue_into(t, child, k, ws, deeper);
                for v in 0..if self.evaluating() { 2 } else { 1 } {
                    let dst = ws.leaf_out[v].as_mut_ptr().add(k * ws.stride);
                    scatter(&child.maps[self.hero], deeper[0].out[v].as_ptr().cast(), dst.cast(), factor);
                }
            }
            if showdown_groups > 0 {
                self.deal_runout(t.street, child, ws, deeper, showdown_groups);
                self.collect_runout(child, ws, &deeper[0], showdown_groups, factor);
            }
        }
    }

    /// Solves continuation `k` on the board of `child`, leaving the result in `deeper[0].out`.
    unsafe fn continue_into(&self, t: &StreetTree, child: &ChanceChild, k: usize, ws: &Workspace, deeper: &mut [Workspace]) {
        unsafe {
            let next = &mut deeper[0];
            let reach = ws.leaf_reach.as_ptr().add(k * ws.stride);
            gather(&child.maps[1 - self.hero][0], reach.cast(), next.reach.as_mut_ptr().cast());
            if !self.evaluating() {
                let own = ws.leaf_own.as_ptr().add(k * ws.stride);
                gather(&child.maps[self.hero][0], own.cast(), next.own.as_mut_ptr().cast());
            }
            self.run(t.continuations[k].1, child.level, deeper, None, None);
        }
    }

    /// Plays all-in lines out on the board of `child`: fills `deeper[0].strength`/`ties`
    /// from the lanes in `ws`.
    unsafe fn deal_runout(&self, street: u8, child: &ChanceChild, ws: &Workspace, deeper: &mut [Workspace], groups: usize) {
        let lv = self.layout.level(street + 1, child.level);
        let (next, rest) = deeper.split_first_mut().unwrap();
        unsafe {
            for g in 0..groups {
                let src = ws.lane_reach.as_ptr().add(g * ws.rows);
                let dst = next.lane_reach.as_mut_ptr().add(g * next.rows);
                gather_rows(&child.maps[1 - self.hero][0], src, dst);
                let strength = next.strength.as_mut_ptr().add(g * next.rows);
                let ties = next.ties.as_mut_ptr().add(g * next.rows);
                if street + 1 == RIVER {
                    let total = next.total.as_mut_ptr().add(g * next.rows);
                    self.showdown(lv, dst, [strength, ties, total, next.running.as_mut_ptr()]);
                } else {
                    std::slice::from_raw_parts_mut(strength, next.rows).fill(F8::zero());
                    std::slice::from_raw_parts_mut(ties, next.rows).fill(F8::zero());
                }
            }
            if street + 1 != RIVER {
                let factor = 1.0 / Layout::cards_to_come(street + 1);
                for grandchild in &lv.children {
                    self.deal_runout(street + 1, grandchild, next, rest, groups);
                    self.collect_runout(grandchild, next, &rest[0], groups, factor);
                }
            }
        }
    }

    unsafe fn collect_runout(&self, child: &ChanceChild, ws: &mut Workspace, from: &Workspace, groups: usize, factor: f32) {
        let factor = F8::splat(factor);
        let maps = &child.maps[self.hero];
        unsafe {
            for g in 0..groups {
                let (src, dst) = (g * from.rows, g * ws.rows);
                scatter_rows(maps, from.strength.as_ptr().add(src), ws.strength.as_mut_ptr().add(dst), factor);
                if !self.linear {
                    scatter_rows(maps, from.ties.as_ptr().add(src), ws.ties.as_mut_ptr().add(dst), factor);
                }
            }
        }
    }

    /// Parallel version of the loop over [`Self::leaves_of_child`]. Tasks return private
    /// results which are added up in a fixed order, so solves are reproducible.
    unsafe fn leaves_parallel(
        &self,
        t: &StreetTree,
        lv: &Level,
        ws: &mut Workspace,
        showdown_groups: usize,
        pool: &[Mutex<Vec<Workspace>>],
    ) {
        enum Task {
            Continue(usize),
            Runout,
        }
        struct Shared<'a>(&'a Workspace);
        // SAFETY: tasks only read from the shared workspace.
        unsafe impl Sync for Shared<'_> {}

        let mut tasks = Vec::new();
        for c in 0..lv.children.len() {
            tasks.extend((0..t.continuations.len()).map(|k| (c, Task::Continue(k))));
            if showdown_groups > 0 {
                tasks.push((c, Task::Runout));
            }
        }
        let shared = Shared(ws);
        let outputs = if self.evaluating() { 2 } else { 1 };
        enum Done {
            Continue([Vec<Block>; 2]),
            Runout([Vec<F8>; 2]),
        }
        let results: Vec<Done> = tasks
            .par_iter()
            .with_max_len(1)
            .map(|(c, task)| {
                let shared = &shared;
                let child = &lv.children[*c];
                let slot = rayon::current_thread_index().unwrap_or(pool.len() - 1);
                let mut deeper = pool[slot].lock().unwrap();
                // SAFETY: every task works on its own (subtree, board) pairs.
                unsafe {
                    match task {
                        Task::Continue(k) => {
                            self.continue_into(t, child, *k, shared.0, &mut deeper);
                            Done::Continue([0, 1].map(|v| if v < outputs { deeper[0].out[v].clone() } else { Vec::new() }))
                        }
                        Task::Runout => {
                            self.deal_runout(t.street, child, shared.0, &mut deeper, showdown_groups);
                            let len = showdown_groups * deeper[0].rows;
                            let ties = if self.linear { Vec::new() } else { deeper[0].ties[..len].to_vec() };
                            Done::Runout([deeper[0].strength[..len].to_vec(), ties])
                        }
                    }
                }
            })
            .collect();
        let factor = 1.0 / Layout::cards_to_come(t.street);
        for ((c, task), result) in tasks.iter().zip(&results) {
            let maps = &lv.children[*c].maps[self.hero];
            unsafe {
                match (task, result) {
                    (Task::Continue(k), Done::Continue(out)) => {
                        for v in 0..outputs {
                            let dst = ws.leaf_out[v].as_mut_ptr().add(k * ws.stride);
                            scatter(maps, out[v].as_ptr().cast(), dst.cast(), factor);
                        }
                    }
                    (_, Done::Runout([strength, ties])) => {
                        let rows = strength.len() / showdown_groups;
                        for g in 0..showdown_groups {
                            let factor = F8::splat(factor);
                            let dst = ws.strength.as_mut_ptr().add(g * ws.rows);
                            scatter_rows(maps, strength.as_ptr().add(g * rows), dst, factor);
                            if !self.linear {
                                let dst = ws.ties.as_mut_ptr().add(g * ws.rows);
                                scatter_rows(maps, ties.as_ptr().add(g * rows), dst, factor);
                            }
                        }
                    }
                    (Task::Runout, _) => unreachable!("results are in task order"),
                }
            }
        }
    }

    /// Writes the values of all terminals for one block of hands into `values`.
    #[inline(always)]
    unsafe fn terminal_values(&self, t: &StreetTree, ws: &mut Workspace, block: usize, values: *mut Block) {
        let lanes = &t.lanes[self.hero];
        unsafe {
            let by_lane = ws.by_lane.as_mut_ptr();
            for g in 0..lanes.seqs.len().div_ceil(LANES) {
                let at = by_lane.add(g * 3 * LANES);
                let column = |buf: &[F8], kind: usize| {
                    for w in 0..WIDE {
                        let rows = buf.as_ptr().add(g * ws.rows + block * BLOCK + w * LANES);
                        let lanes = F8::transpose(std::array::from_fn(|i| *rows.add(i)));
                        for (lane, v) in lanes.into_iter().enumerate() {
                            (*at.add(kind * LANES + lane)).0[w] = v;
                        }
                    }
                };
                column(&ws.total, 0);
                if g * LANES < lanes.num_showdown {
                    column(&ws.strength, 1);
                    if !self.linear {
                        column(&ws.ties, 2);
                    }
                }
            }
            for v in &lanes.values {
                let at = by_lane.add(v.lane / LANES * 3 * LANES + v.lane % LANES);
                let mut value = *at * Block::splat(v.total);
                if v.lane < lanes.num_showdown {
                    value = (*at.add(LANES)).mul_add(Block::splat(v.strength), value);
                    if !self.linear {
                        value = (*at.add(2 * LANES)).mul_add(Block::splat(v.tie), value);
                    }
                }
                *values.add(v.target) = value;
            }
        }
    }

    unsafe fn backward_train(
        &self,
        t: &StreetTree,
        lv: &Level,
        level: usize,
        ws: &mut Workspace,
        update: &Update,
        reach_sum: f32,
    ) {
        let p = self.hero;
        let offset = self.layout.cell_offset(t, lv, p);
        let cells_per_block = t.cells_per_hand(p) * BLOCK;
        unsafe {
            let meta = &mut *self.tables.meta[p].as_ptr().add(t.meta_base + level);
            let discount = update.discount(meta.updated);
            let share = Block::splat(update.share(meta.updated));
            meta.updated = update.iteration;
            // Choose a scale under which no regret can exceed the range of a cell.
            let old_scale = meta.scale;
            meta.bound = meta.bound * discount.positive.max(discount.negative) + self.layout.payoff_range * reach_sum;
            if C::MAX == f32::MAX {
                meta.scale = 1.0;
            } else if meta.scale == 0.0 || !(C::MAX / 64.0..C::MAX * 0.9).contains(&(meta.bound / meta.scale)) {
                // The floor keeps the scale invertible when the opponent hardly ever gets here.
                meta.scale = (meta.bound / (C::MAX / 4.0)).max(1e-30);
            }
            let rescale = if old_scale > 0.0 { old_scale / meta.scale } else { 1.0 };
            let positive = Block::splat(discount.positive * rescale);
            let negative = Block::splat(discount.negative * rescale);
            let gain = Block::splat(1.0 / meta.scale);
            let decay = Block::splat(discount.sums);
            let floor = Block::splat(if update.clip { 0.0 } else { f32::NEG_INFINITY });

            let own = ws.seqs.as_mut_ptr();
            let sigma = ws.sigma.as_mut_ptr();
            let values = ws.values[0].as_mut_ptr();
            for block in 0..lv.pad[p] / BLOCK {
                let regrets = self.tables.regrets[p].as_ptr().add(offset + block * cells_per_block);
                let sums = self.tables.sums[p].as_ptr().add(offset + block * cells_per_block);
                *own = ws.own[block] * share;
                for &n in &t.nodes_of[p] {
                    let node = t.nodes.get_unchecked(n);
                    normalize(regrets.add((node.first_seq - 1) * BLOCK), node.num_actions, sigma.add(node.first_seq));
                    let reach = *own.add(node.parent_seq[p]);
                    for a in node.first_seq..node.first_seq + node.num_actions {
                        *own.add(a) = reach * *sigma.add(a);
                    }
                }

                self.terminal_values(t, ws, block, values);
                for (k, &(leaf, _)) in t.continuations.iter().enumerate() {
                    *values.add(t.nodes.len() + leaf) = ws.leaf_out[0][k * ws.stride + block];
                }

                for (n, node) in t.nodes.iter().enumerate().rev() {
                    let children = t.children.as_ptr().add(node.first_child);
                    let child = |a: usize| *values.add(*children.add(a));
                    let mut value = Block::zero();
                    if node.player != p {
                        for a in 0..node.num_actions {
                            value += child(a);
                        }
                    } else {
                        for a in 0..node.num_actions {
                            value = child(a).mul_add(*sigma.add(node.first_seq + a), value);
                        }
                        for a in 0..node.num_actions {
                            let cell = (node.first_seq - 1 + a) * BLOCK;
                            let old = Block::load(regrets.add(cell));
                            let kept = old * old.if_negative(negative, positive);
                            (child(a) - value).mul_add(gain, kept).max(floor).store(regrets.add(cell));
                            let sum = Block::load(sums.add(cell));
                            sum.mul_add(decay, *own.add(node.first_seq + a)).store(sums.add(cell));
                        }
                    }
                    *values.add(n) = value;
                }
                ws.out[0][block] = *values;
            }
            ws.out[0][lv.pad[p] / BLOCK] = Block::zero();
        }
    }

    unsafe fn backward_evaluate(&self, t: &StreetTree, lv: &Level, ws: &mut Workspace, mut probe: Option<&mut Probe>) {
        let p = self.hero;
        let cells_per_block = t.cells_per_hand(p) * BLOCK;
        unsafe {
            let cells = self.tables.sums[p].as_ptr().add(self.layout.cell_offset(t, lv, p));
            let sigma = ws.sigma.as_mut_ptr();
            let [average, best] = [0, 1].map(|v| ws.values[v].as_mut_ptr());
            for block in 0..lv.pad[p] / BLOCK {
                let sums = cells.add(block * cells_per_block);
                self.terminal_values(t, ws, block, average);
                for v in &t.lanes[p].values {
                    *best.add(v.target) = *average.add(v.target);
                }
                for (k, &(leaf, _)) in t.continuations.iter().enumerate() {
                    *average.add(t.nodes.len() + leaf) = ws.leaf_out[0][k * ws.stride + block];
                    *best.add(t.nodes.len() + leaf) = ws.leaf_out[1][k * ws.stride + block];
                }
                for (n, node) in t.nodes.iter().enumerate().rev() {
                    let children = t.children.as_ptr().add(node.first_child);
                    let (mut mean, mut top) = (Block::zero(), Block::zero());
                    if node.player != p {
                        for a in 0..node.num_actions {
                            mean += *average.add(*children.add(a));
                            top += *best.add(*children.add(a));
                        }
                    } else {
                        normalize(sums.add((node.first_seq - 1) * BLOCK), node.num_actions, sigma);
                        top = Block::splat(f32::NEG_INFINITY);
                        for a in 0..node.num_actions {
                            mean = (*average.add(*children.add(a))).mul_add(*sigma.add(a), mean);
                            top = top.max(*best.add(*children.add(a)));
                        }
                    }
                    if let Some(probe) = &mut probe
                        && probe.node == n
                    {
                        for a in 0..node.num_actions {
                            probe.actions[a][block] = *average.add(*children.add(a));
                        }
                    }
                    *average.add(n) = mean;
                    *best.add(n) = top;
                }
                ws.out[0][block] = *average;
                ws.out[1][block] = *best;
            }
            for out in &mut ws.out {
                out[lv.pad[p] / BLOCK] = Block::zero();
            }
        }
    }
}

/// Equity of every hand of `p` against the opponent's reach when the board is dealt out.
pub fn runout_equity(layout: &Layout, street: u8, level: usize, p: usize, opp_reach: &[f32]) -> Vec<f32> {
    fn rec(layout: &Layout, street: u8, level: usize, p: usize, reach: &[F8]) -> Vec<[F8; 2]> {
        let lv = layout.level(street, level);
        let mut out = vec![[F8::zero(); 2]; lv.pad[p] + 1];
        if street == RIVER {
            let mut parts = [0; 3].map(|_| vec![F8::zero(); lv.pad[p]]);
            let mut running = vec![F8::zero(); running_rows(lv.pad[1 - p])];
            let [s, d, t] = &mut parts;
            // SAFETY: `reach` has one zero row after the opponent's hands, the outputs have one
            // row per hand, and this is a river.
            unsafe {
                let out = [s.as_mut_ptr(), d.as_mut_ptr(), t.as_mut_ptr(), running.as_mut_ptr()];
                showdown::<false>(lv, p, reach.as_ptr(), out);
            }
            out.iter_mut().zip(s.iter().zip(t.iter())).for_each(|(o, (&s, &t))| *o = [s, t]);
            return out;
        }
        let parts: Vec<Vec<[F8; 2]>> = lv
            .children
            .par_iter()
            .map(|c| {
                let next: Vec<F8> =
                    c.maps[1 - p][0].iter().map(|&i| reach[i as usize]).chain([F8::zero()]).collect();
                rec(layout, street + 1, c.level, p, &next)
            })
            .collect();
        for (c, part) in lv.children.iter().zip(&parts) {
            for map in &c.maps[p] {
                for (&i, v) in map.iter().zip(part) {
                    let o = &mut out[i as usize];
                    *o = [o[0] + v[0], o[1] + v[1]];
                }
            }
        }
        out
    }
    let pad = layout.level(street, level).pad;
    let rows: Vec<F8> = opp_reach[..pad[1 - p]].iter().map(|&r| F8::splat(r)).chain([F8::zero()]).collect();
    let share = |[s, t]: [F8; 2]| {
        let (s, t) = (s.to_array()[0], t.to_array()[0]);
        if t > 0.0 { s / (2.0 * t) } else { 0.0 }
    };
    rec(layout, street, level, p, &rows)[..pad[p]].iter().map(|&v| share(v)).collect()
}

/// Reach of compatible opponent hands for every hand of `p`, given plain hand vectors.
pub fn compatible_reach(level: &Level, p: usize, opp_reach: &[f32]) -> Vec<f32> {
    let rows: Vec<F8> = opp_reach[..level.pad[1 - p]].iter().map(|&r| F8::splat(r)).chain([F8::zero()]).collect();
    let mut out = vec![F8::zero(); level.pad[p]];
    // SAFETY: `rows` has the padded hand count plus one rows and `out` one row per padded hand.
    unsafe { totals(level, p, rows.as_ptr(), out.as_mut_ptr()) };
    out.iter().map(|v| v.to_array()[0]).collect()
}
