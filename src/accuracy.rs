//! Solving until a target is reached. The exact engine knows how good its strategies are; the
//! sampling engine has to find out. Now and then a counter-strategy is trained for every player
//! while the others stick to their average strategies, and what these gain is measured. They
//! start from what the solver has learned, so a share of its deals is enough to train them: that
//! finds four fifths of what the best responses would gain in small spots, and little more than
//! half of it with four players. More training finds more, but only slowly: time spent on
//! solving instead brings the exploitability down faster than a longer check would find the rest.

use crate::sampled::Responses;
use crate::solve::{Finish, Gains, Solution, Solver, free_memory, room_to_test};
use std::time::{Duration, Instant};

/// Deals to train on, as shares of those of the solve: for an impression, and before it is
/// believed that the target is reached.
const TRAINING: [f64; 2] = [0.05, 0.3];
/// Seconds before the first check, and more of them per GiB of tables.
const FIRST: f64 = 0.5;
const FIRST_PER_GIB: f64 = 5.0;
/// Time from the start until the next check, relative to now.
const STEPS: [f64; 2] = [1.15, 1.6];
/// Exploitability falls about like this power of the time spent: half of it takes four times
/// as long.
pub const POWER: f64 = 0.5;
/// Results of tests should be this precise.
const PRECISION: f64 = 0.1;
/// Time for a test, unless it is precise enough earlier: this much at least, and this many times
/// that of the training before it.
const TEST: Duration = Duration::from_millis(200);
const TEST_SHARE: u32 = 2;

/// Finds out whether a sampled solve has reached its target.
pub struct Checker {
    responses: Responses,
    /// Time spent on the solve when the next check is due.
    next: f64,
}

/// What a check has found, see [`Solution::note`].
pub struct Found {
    pub gains: Gains,
    /// Time that it took.
    pub seconds: f64,
}

impl Checker {
    /// For a solve that is about to go on; `None` if it has no use for one.
    pub fn new(s: &Solution) -> Result<Option<Checker>, String> {
        let Solver::Sampling(solver) = &s.solver else { return Ok(None) };
        if s.limits.target <= 0.0 || s.reached().is_some() {
            return Ok(None);
        }
        let table = s.table_bytes() as u64 / 2;
        room_to_test(table, free_memory(0))?;
        let first = FIRST + FIRST_PER_GIB * table as f64 / (1u64 << 30) as f64;
        Ok(Some(Checker { responses: solver.responses()?, next: s.seconds.max(first) }))
    }

    pub fn due(&self, s: &Solution) -> bool {
        s.reached().is_none() && s.seconds >= self.next
    }

    /// Measures the strategies as they are now. Returns nothing if `stop` cuts it short.
    pub fn check(&mut self, s: &Solution, stop: &(dyn Fn() -> bool + Sync)) -> Option<Found> {
        let Solver::Sampling(solver) = &s.solver else { return None };
        let start = Instant::now();
        let spent = || s.seconds + start.elapsed().as_secs_f64();
        let late = || stop() || spent() >= s.limits.seconds;
        let target = s.limits.target / 100.0 * s.pot_worth();
        solver.start_over(&mut self.responses);
        let (mut trained, mut gains) = (0, s.no_gains());
        for share in TRAINING {
            let deals = (solver.deals() as f64 * share) as u64 - trained;
            trained += deals;
            gains = s.no_gains();
            for p in 0..s.tree.rules.num_players {
                let training = Instant::now();
                solver.train(&mut self.responses, p, deals, &late);
                let (time, test) = (TEST.max(training.elapsed() * TEST_SHARE), Instant::now());
                let precise = |gain: f64, error: f64| error <= PRECISION * gain.max(target);
                gains.add(solver.test(&self.responses, p, &|d| precise(d.gain.mean, d.gain.error) || test.elapsed() > time, stop));
            }
            if stop() {
                return None;
            }
            if s.exploitability(&gains) > s.limits.target || late() {
                break;
            }
        }
        let (seconds, now) = (start.elapsed().as_secs_f64(), spent());
        // Aim at the moment at which the target should be reached.
        let ahead = (s.exploitability(&gains) / s.limits.target).max(1.0).powf(1.0 / POWER);
        self.next = (now * ahead.clamp(STEPS[0], STEPS[1])).max(now + 2.0 * seconds);
        // The last look should not be long before the end.
        let last = 0.9 * s.limits.seconds;
        if now < 0.8 * s.limits.seconds {
            self.next = self.next.min(last);
        }
        Some(Found { gains, seconds })
    }
}

/// Goes on for about as long as `slice`, as [`Solution::advance`] does, and checks the accuracy
/// when it is time to.
pub fn advance(
    s: &mut Solution,
    checker: &mut Option<Checker>,
    slice: Duration,
    stop: &(dyn Fn() -> bool + Sync),
) -> Option<Finish> {
    let finish = s.advance(slice, stop);
    let Some(checker) = checker.as_mut().filter(|c| c.due(s) && !stop()) else { return finish };
    if let Some(found) = checker.check(s, stop) {
        s.note(found);
    }
    s.reached()
}
