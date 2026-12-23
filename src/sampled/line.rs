//! Learning a hand that was played.
//!
//! People do things that nobody does in equilibrium. Then no hands are behind such a step, and
//! the decisions after it are never visited, so what the solver says there means nothing. Along
//! the line of a hand that was played, two things are different:
//!
//! * Players *slip*: now and then a hand takes the step that was played by mistake, and the less
//!   that costs, the more often it does (a quantal response). Behind an all-in of far too many
//!   chips are therefore the hands that lose the least by it, and not just any two cards. Where
//!   the step is a good one, slips hardly matter. What it costs has to be learned as well, so
//!   what comes after the step is a moving target at first, and later deals count for much more.
//! * The walk is *steered*: it follows the line more often than the strategies would, and what
//!   it learns there counts for so much less. That is importance sampling as in online outcome
//!   sampling (Lisý, Lanctot and Bowling 2015). So the solver knows as much about what comes
//!   after rare steps as about anything else.
//!
//! The player who is judged slips into all other actions as well, and is steered into them:
//! what a mistake costs depends on how the others answer to it, which they have to learn.

use super::*;
use crate::table::{as_bytes, as_bytes_mut};

/// How often those hands slip that lose the least by it: into the step that was played, and into
/// each of the other actions of the player who is judged.
const SLIP: f32 = 0.02;
const TRY: f32 = 0.01;
/// Loss on top of that, as a share of the pot, that makes slipping less likely by a factor of e.
const TEMPER: f64 = 0.15;
/// How often the walk follows the line whatever the strategy says, and how often it takes one of
/// the other actions of the player who is judged, for hands that do so by themselves much more
/// often than [`DOUBT`]. Below, it is not worth the time.
const STEER: f32 = 0.5;
const STEER_JUDGED: [f32; 2] = [0.35, 0.3];
const DOUBT: f32 = 0.01;

pub struct Step {
    node: usize,
    /// Position of what was played among the actions of the node.
    pub taken: usize,
    pub actions: usize,
    judged: bool,
    /// Loss that makes slipping less likely by a factor of e.
    temper: f64,
    /// First cells in the two tables. There is a row for every information set.
    care: usize,
    values: usize,
}

impl Step {
    /// How often a hand slips into an action if nothing speaks against it.
    #[inline(always)]
    fn most(&self, action: usize) -> f32 {
        match () {
            _ if action == self.taken => SLIP,
            _ if self.judged => TRY,
            _ => 0.0,
        }
    }

    /// How often the walk takes each action of a hand that slips as in `sigma`.
    pub fn steered(&self, sigma: &[f32]) -> [f32; MAX_ACTIONS] {
        let mut drawn = [0.0; MAX_ACTIONS];
        let [follow, others] = if self.judged { STEER_JUDGED } else { [STEER, 0.0] };
        let mut left = 1.0;
        for (a, &p) in sigma.iter().enumerate() {
            let share = if a == self.taken { follow } else { others / (sigma.len() - 1) as f32 };
            drawn[a] = share * p / (p + DOUBT);
            left -= drawn[a];
        }
        drawn.iter_mut().zip(sigma).for_each(|(d, &p)| *d += left * p);
        drawn
    }
}

/// The line that was played; without steps if there is none.
pub struct Line {
    steps: Vec<Step>,
    /// One minus how much is left of [`Step::most`] for each action, which is 0 at first.
    care: Table<f32>,
    /// Values of all actions so far and the weight behind them.
    values: Table<f32>,
}

impl Line {
    pub fn new(tree: &Tree, payoffs: &Payoffs, cards: &CardModel) -> Result<Line, String> {
        let (mut steps, mut care, mut values) = (Vec::new(), 0, 0);
        for &(node, child) in &tree.line {
            let (node, child) = (node as usize, child as usize);
            let at = &tree.nodes[node];
            let actions = at.num_actions as usize;
            let temper = TEMPER * payoffs.worth(tree.state_at(node).pot());
            let judged = tree.rules.judged == Some(at.player as usize);
            steps.push(Step { node, taken: child - at.first_child as usize, actions, judged, temper, care, values });
            let grouping = &cards.groupings[at.street as usize];
            let sets = grouping.slices(at.street) * grouping.len();
            care += sets * actions;
            values += sets * (actions + 1);
        }
        Ok(Line { steps, care: Table::zeroed(care, false)?, values: Table::zeroed(values, false)? })
    }

    /// Number of steps.
    pub fn len(&self) -> usize {
        self.steps.len()
    }

    pub fn step(&self, k: usize) -> &Step {
        &self.steps[k]
    }

    /// Node of a step, or one that does not exist after the last.
    #[inline(always)]
    pub fn node(&self, k: usize) -> usize {
        self.steps.get(k).map_or(usize::MAX, |s| s.node)
    }

    /// The step at a node; the number of steps if the line does not go through it.
    pub fn from(&self, node: usize) -> usize {
        self.steps.iter().position(|s| s.node == node).unwrap_or(self.steps.len())
    }

    /// How often an information set slips into an action.
    #[inline(always)]
    fn slip(&self, step: &Step, set: usize, action: usize) -> f32 {
        step.most(action) * (1.0 - self.care.as_slice()[step.care + set * step.actions + action])
    }

    /// What an information set really does at a step, given its strategy.
    #[inline(always)]
    pub fn mix(&self, k: usize, set: usize, sigma: &mut [f32]) {
        let step = &self.steps[k];
        let mut kept = 1.0;
        let slips: [f32; MAX_ACTIONS] = std::array::from_fn(|a| if a < sigma.len() { self.slip(step, set, a) } else { 0.0 });
        slips.iter().for_each(|s| kept -= s);
        sigma.iter_mut().zip(slips).for_each(|(p, slip)| *p = *p * kept + slip);
    }

    /// How often the groups `present` slip into each action, the first group being `first`:
    /// `out[action][position in present]` in rows of `len` vectors, and then a row with how often
    /// they do not.
    ///
    /// # Safety
    /// `out` must hold the rows.
    pub unsafe fn slips(&self, k: usize, first: usize, present: &[u16], len: usize, out: *mut F8) {
        let step = &self.steps[k];
        unsafe {
            (0..len).for_each(|i| *out.add(step.actions * len + i) = F8::splat(1.0));
            let kept = out.add(step.actions * len).cast::<f32>();
            for a in 0..step.actions {
                *out.add((a + 1) * len - 1) = F8::zero();
                let row = out.add(a * len).cast::<f32>();
                for (i, &g) in present.iter().enumerate() {
                    let slip = self.slip(step, first + g as usize, a);
                    *row.add(i) = slip;
                    *kept.add(i) -= slip;
                }
            }
        }
    }

    /// Takes in what the actions of a step were worth on one deal: `values[action][position in
    /// present]` in rows of `row` values, already multiplied by `mass`.
    ///
    /// # Safety
    /// The rows must be as long as that.
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn learn(&self, k: usize, first: usize, present: &[u16], row: usize, values: *const f32, mass: *const f32, weight: f32) {
        let step = &self.steps[k];
        for (i, &g) in present.iter().enumerate() {
            unsafe {
                let cells = self.values.as_ptr().add(step.values + (first + g as usize) * (step.actions + 1));
                let add = |cell: usize, x: f32| {
                    let cell = Racy::new(cells.add(cell));
                    cell.set(cell.get() + x * weight);
                };
                (0..step.actions).for_each(|a| add(a, *values.add(a * row + i)));
                add(step.actions, *mass.add(i));
            }
        }
    }

    /// Works out again how tempting every action is, from all that was learned so far.
    pub fn refresh(&mut self) {
        for (k, step) in self.steps.iter().enumerate() {
            let n = step.actions;
            let end = self.steps.get(k + 1).map_or(self.care.len(), |s| s.care);
            let sets = (end - step.care) / n;
            let rows = || self.values.as_slice()[step.values..][..sets * (n + 1)].chunks_exact(n + 1);
            let known = |row: &&[f32]| row[n] > 0.0;
            let loss = |row: &[f32], a: usize| {
                let best = row[..n].iter().fold(f32::MIN, |m, &v| m.max(v));
                ((best - row[a]) / row[n]) as f64
            };
            let (count, mass) = rows().filter(known).fold((0, 0.0), |(n_, sum), row| (n_ + 1, sum + row[n] as f64));
            // Whoever does something absurd has the least absurd hands for it. What is known of
            // hands that hardly ever came up is too uncertain to tell which these are.
            let common = |row: &&[f32]| row[n] as f64 > 0.1 * mass / count as f64;
            let mut least = [f64::MAX; MAX_ACTIONS];
            for row in rows().filter(known).filter(common) {
                (0..n).for_each(|a| least[a] = least[a].min(loss(row, a)));
            }
            for (care, row) in self.care.as_mut_slice()[step.care..end].chunks_exact_mut(n).zip(rows()).filter(|(_, row)| known(row)) {
                for a in (0..n).filter(|&a| step.most(a) > 0.0) {
                    care[a] = 1.0 - (-(loss(row, a) - least[a]).max(0.0) / step.temper).exp() as f32;
                }
            }
        }
    }

    /// Names and contents of the tables: how often hands slip, and what it takes to go on
    /// learning that. There are none without a line.
    pub fn tables(&self) -> Vec<(&'static str, &[u8])> {
        let tables = [("line.care", &self.care), ("line.values", &self.values)];
        tables.into_iter().filter(|_| self.len() > 0).map(|(name, t)| (name, as_bytes(t.as_slice()))).collect()
    }

    pub fn tables_mut(&mut self) -> Vec<(&'static str, &mut [u8])> {
        let any = self.len() > 0;
        let tables = [("line.care", &mut self.care), ("line.values", &mut self.values)];
        tables.into_iter().filter(|_| any).map(|(name, t)| (name, as_bytes_mut(t.as_mut_slice()))).collect()
    }
}

/// How much more a deal counts for all that comes after a step of the line, in addition to what
/// it counts for elsewhere, which grows with its number already.
pub fn lateness(deal: u64) -> f32 {
    ((deal + 1) as f32 * 1e-5).powi(2)
}
