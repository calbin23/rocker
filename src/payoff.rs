//! What each player wins or loses at the end of a hand: side pots, rake and ICM.

use crate::betting::{MAX_PLAYERS, PREFLOP, Rules};
use crate::config::{Config, UNITS_PER_BB};
use crate::icm::Icm;
use crate::tree::Terminal;

#[derive(Clone)]
pub struct Payoffs {
    pub num_players: usize,
    /// Stacks before posting, in internal chips.
    start: [i32; MAX_PLAYERS],
    /// Antes paid by each player.
    antes: [i32; MAX_PLAYERS],
    dead: i32,
    /// Fraction taken from the pot, cap in internal chips, and whether preflop pots are exempt.
    rake: Option<(f64, f64, bool)>,
    icm: Option<IcmPayoffs>,
}

#[derive(Clone)]
struct IcmPayoffs {
    model: Icm,
    /// Equities before the hand; payoffs are changes relative to these.
    baseline: [f64; MAX_PLAYERS],
    /// What knocking out each player pays.
    bounties: [f64; MAX_PLAYERS],
}

impl Payoffs {
    pub fn new(rules: &Rules) -> Result<Payoffs, String> {
        let config: &Config = &rules.config;
        let n = rules.num_players;
        let initial = rules.initial_state();
        let start = rules.start_stacks;
        let antes = std::array::from_fn(|p| start[p] - initial.stack[p] - initial.committed[p]);
        let rake = config.rake.as_ref().filter(|r| r.percent > 0.0).map(|r| {
            let cap = r.cap / config.big_blind() * UNITS_PER_BB;
            (r.percent / 100.0, cap, r.no_flop_no_drop)
        });
        let icm = match &config.icm {
            None => None,
            Some(cfg) => {
                let mut others: Vec<f64> = cfg.others.iter().map(|&s| config.to_units(s) as f64).collect();
                for &(count, stack) in &cfg.field {
                    others.extend(std::iter::repeat_n(config.to_units(stack) as f64, count));
                }
                // A spot's pot belongs to nobody yet but is still in play at this table.
                let chips: i32 = start[..n].iter().sum::<i32>()
                    + if config.spot.is_some() { initial.dead } else { 0 };
                let model = Icm::new(&cfg.payouts, &others, chips as f64)?;
                let mut baseline = [0.0; MAX_PLAYERS];
                let stacks: Vec<f64> = start[..n].iter().map(|&s| s as f64).collect();
                model.equities(&stacks, &stacks, &mut baseline[..n]);
                let bounties = std::array::from_fn(|p| cfg.bounties.get(p).copied().unwrap_or(0.0));
                Some(IcmPayoffs { model, baseline, bounties })
            }
        };
        Ok(Payoffs { num_players: n, start, antes, dead: initial.dead, rake, icm })
    }

    pub fn is_icm(&self) -> bool {
        self.icm.is_some()
    }

    /// Under chip EV (even with rake) half a pot is worth exactly the mean of winning and
    /// losing it, and folded players do not care who wins.
    pub fn is_linear(&self) -> bool {
        self.icm.is_none()
    }

    /// What internal chips are worth, in the unit of the payoffs. For prizes, that is roughly what
    /// winning them adds to a player's equity.
    pub fn worth(&self, chips: i32) -> f64 {
        let bb = chips as f64 / UNITS_PER_BB;
        let Some(icm) = &self.icm else { return bb };
        let all = self.start[..self.num_players].iter().map(|&s| s as f64 / UNITS_PER_BB).sum::<f64>();
        icm.baseline[..self.num_players].iter().sum::<f64>() / all * bb
    }

    /// Unit of the payoffs, for display.
    pub fn unit(&self) -> &'static str {
        if self.is_icm() { "prize" } else { "bb" }
    }

    pub fn pot(&self, t: &Terminal) -> i32 {
        self.dead + t.committed[..self.num_players].iter().sum::<i32>()
    }

    /// Chips each player takes out of the pot. `strength` ranks the hands of the players
    /// still in; it is ignored for folded players and when only one player is left.
    fn winnings(&self, t: &Terminal, strength: &[u16; MAX_PLAYERS]) -> [f64; MAX_PLAYERS] {
        let n = self.num_players;
        let committed = &t.committed[..n];
        let active = |p: usize| t.folded >> p & 1 == 0;
        let mut won = [0.0; MAX_PLAYERS];

        // The part of the largest bet nobody matched goes back to its owner, rake-free.
        let top = (0..n).max_by_key(|&p| (committed[p], active(p))).unwrap();
        let matched = (0..n).filter(|&p| p != top).map(|p| committed[p]).max().unwrap_or(0);
        let uncalled = committed[top] - matched;
        won[top] += uncalled as f64;

        let pot = (self.pot(t) - uncalled) as f64;
        let fold_out = (0..n).filter(|&p| active(p)).count() == 1;
        let rake = match self.rake {
            Some((_, _, true)) if fold_out && t.street == PREFLOP => 0.0,
            Some((fraction, cap, _)) => (pot * fraction).min(cap),
            None => 0.0,
        };
        let keep = if pot > 0.0 { 1.0 - rake / pot } else { 1.0 };

        // Peel off one layer per distinct amount committed by the players still in.
        let mut below = 0;
        let mut left = pot;
        let mut dead = self.dead;
        if dead > 0 && (0..n).any(|p| active(p) && committed[p] == 0) {
            // Some were all-in before the first bet that counts here, and play for this alone.
            self.split(dead as f64 * keep, active, strength, &mut won);
            left -= dead as f64;
            dead = 0;
        }
        loop {
            let level = (0..n).filter(|&p| active(p) && committed[p].min(matched) > below).map(|p| committed[p].min(matched)).min();
            let Some(level) = level else { break };
            let layer = dead + committed.iter().map(|&c| c.min(level) - c.min(below)).sum::<i32>();
            dead = 0;
            left -= layer as f64;
            self.split(layer as f64 * keep, |p| active(p) && committed[p] >= level, strength, &mut won);
            below = level;
        }
        if left > 0.0 {
            // Only dead money: nobody still in has live chips matched by another player.
            self.split(left * keep, active, strength, &mut won);
        }
        won
    }

    fn split(
        &self,
        amount: f64,
        eligible: impl Fn(usize) -> bool,
        strength: &[u16; MAX_PLAYERS],
        won: &mut [f64; MAX_PLAYERS],
    ) {
        let n = self.num_players;
        let best = (0..n).filter(|&p| eligible(p)).map(|p| strength[p]).max().unwrap();
        let winners = (0..n).filter(|&p| eligible(p) && strength[p] == best);
        let share = amount / winners.clone().count() as f64;
        winners.for_each(|p| won[p] += share);
    }

    /// Pays the bounty of a player who lost everything to whoever wins the last of their chips.
    fn collect(&self, busted: usize, bounty: f64, t: &Terminal, strength: &[u16; MAX_PLAYERS], out: &mut [f64; MAX_PLAYERS]) {
        let owed = t.committed[busted];
        self.split(bounty, |p| t.folded >> p & 1 == 0 && t.committed[p] >= owed, strength, out);
    }

    /// Payoff of every player: big blinds won or lost relative to the start of the hand, or
    /// the change in prize equity under ICM.
    pub fn settle(&self, t: &Terminal, strength: &[u16; MAX_PLAYERS]) -> [f64; MAX_PLAYERS] {
        let n = self.num_players;
        let won = self.winnings(t, strength);
        let mut out = [0.0; MAX_PLAYERS];
        match &self.icm {
            None => {
                for p in 0..n {
                    out[p] = (won[p] - (self.antes[p] + t.committed[p]) as f64) / UNITS_PER_BB;
                }
            }
            Some(icm) => {
                let start: [f64; MAX_PLAYERS] = std::array::from_fn(|p| self.start[p] as f64);
                let stacks: [f64; MAX_PLAYERS] = std::array::from_fn(|p| {
                    (self.start[p] - self.antes[p] - t.committed[p]) as f64 + won[p]
                });
                icm.model.equities(&stacks[..n], &start[..n], &mut out[..n]);
                for p in 0..n {
                    out[p] -= icm.baseline[p];
                    if stacks[p] <= 0.0 && icm.bounties[p] > 0.0 {
                        self.collect(p, icm.bounties[p], t, strength, &mut out);
                    }
                }
            }
        }
        out
    }

    /// Prize equity (or stack in big blinds) of a player before the hand.
    pub fn baseline(&self, p: usize) -> f64 {
        match &self.icm {
            Some(icm) => icm.baseline[p],
            None => self.start[p] as f64 / UNITS_PER_BB,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::betting::{FLOP, RIVER};

    fn payoffs(toml: &str) -> Payoffs {
        Payoffs::new(&Rules::new(&Config::from_toml(toml).unwrap()).unwrap()).unwrap()
    }

    fn terminal(committed: &[i32], folded: u16, street: u8) -> Terminal {
        let mut c = [0; MAX_PLAYERS];
        c[..committed.len()].copy_from_slice(committed);
        Terminal { committed: c, folded, street }
    }

    fn strengths(s: &[u16]) -> [u16; MAX_PLAYERS] {
        let mut out = [0; MAX_PLAYERS];
        out[..s.len()].copy_from_slice(s);
        out
    }

    #[track_caller]
    fn check(got: [f64; MAX_PLAYERS], want: &[f64]) {
        for (g, w) in got.iter().zip(want) {
            assert!((g - w).abs() < 1e-9, "{got:?} vs {want:?}");
        }
    }

    #[test]
    fn side_pots() {
        let p = payoffs("[game]\nstacks = [10, 30, 100]");
        let t = terminal(&[10_000, 30_000, 30_000], 0, FLOP);
        // Shortest stack has the best hand: it wins 30, the second best wins the 40 side pot.
        check(p.settle(&t, &strengths(&[9, 5, 3])), &[20.0, 10.0, -30.0]);
        check(p.settle(&t, &strengths(&[9, 5, 5])), &[20.0, -10.0, -10.0]);
        check(p.settle(&t, &strengths(&[1, 5, 3])), &[-10.0, 40.0, -30.0]);
        // Folded chips stay in; the unmatched part of the last bet is returned.
        let t = terminal(&[10_000, 4_000, 25_000], 0b010, FLOP);
        check(p.settle(&t, &strengths(&[9, 9, 3])), &[14.0, -4.0, -10.0]);
    }

    #[test]
    fn players_who_were_all_in_before_play_for_the_old_pot() {
        let p = payoffs("[spot]\nboard = \"AsKd2c\"\npot = 15\nstacks = [0, 20, 30]\nranges = [\"AA\", \"KK\", \"QQ\"]");
        let bet = terminal(&[0, 20_000, 20_000], 0, FLOP);
        check(p.settle(&bet, &strengths(&[9, 5, 3])), &[15.0, 20.0, -20.0]);
        check(p.settle(&bet, &strengths(&[1, 5, 5])), &[0.0, 7.5, 7.5]);
        // The last one folds, or nobody bets.
        check(p.settle(&terminal(&[0, 8000, 5000], 0b100, FLOP), &strengths(&[3, 9, 0])), &[0.0, 20.0, -5.0]);
        check(p.settle(&terminal(&[0, 0, 0], 0, RIVER), &strengths(&[7, 2, 3])), &[15.0, 0.0, 0.0]);
    }

    #[test]
    fn antes_and_dead_money() {
        let p = payoffs("[game]\nstacks = [100, 100, 100]\nante = 1");
        let t = terminal(&[0, 500, 1000], 0b011, PREFLOP);
        check(p.settle(&t, &strengths(&[])), &[-1.0, -1.5, 2.5]);
        let spot = payoffs(
            "[spot]\nboard = \"AsKsQs\"\npot = 6\nstacks = [50, 50]\nranges = [\"AA\", \"KK\"]",
        );
        let t = terminal(&[0, 0], 0, RIVER);
        check(spot.settle(&t, &strengths(&[2, 1])), &[6.0, 0.0]);
        check(spot.settle(&t, &strengths(&[1, 1])), &[3.0, 3.0]);
    }

    #[test]
    fn rake() {
        let p = payoffs("[game]\nstacks = [100, 100]\n[rake]\npercent = 5\ncap = 1.5");
        // 20bb pot pays 1bb; bets nobody called are not raked; preflop folds are free.
        check(p.settle(&terminal(&[10_000, 10_000], 0, RIVER), &strengths(&[2, 1])), &[9.0, -10.0]);
        check(p.settle(&terminal(&[10_000, 30_000], 0b01, RIVER), &strengths(&[])), &[-10.0, 9.0]);
        check(p.settle(&terminal(&[100_000, 100_000], 0, RIVER), &strengths(&[2, 1])), &[98.5, -100.0]);
        check(p.settle(&terminal(&[500, 1000], 0b01, PREFLOP), &strengths(&[])), &[-0.5, 0.5]);
    }

    #[test]
    fn chips_and_equity_are_conserved() {
        let chip = payoffs("[game]\nstacks = [10, 30, 55, 80]\nante = 0.25");
        let icm = payoffs(
            "[game]\nstacks = [10, 30, 55, 80]\nante = 0.25\n[icm]\npayouts = [50, 30, 20]",
        );
        let mut x = 7u32;
        let mut next = |n: u32| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 16) % n
        };
        for _ in 0..500 {
            let caps = [9750u32, 29_750, 54_750, 79_750];
            let bet = next(80_000);
            let folded = next(15) as u16;
            let committed: Vec<i32> = (0..4)
                .map(|p| if folded >> p & 1 == 1 { next(bet.min(caps[p]).max(1)) } else { bet.min(caps[p]) } as i32)
                .collect();
            let t = terminal(&committed, folded, FLOP);
            let s = strengths(&[next(3) as u16, next(3) as u16, next(3) as u16, next(3) as u16]);
            assert!(chip.settle(&t, &s).iter().sum::<f64>().abs() < 1e-9);
            // Three prizes among four players are always fully paid out.
            assert!(icm.settle(&t, &s).iter().sum::<f64>().abs() < 1e-9);
        }
    }

    #[test]
    fn bounties_go_to_the_winner_of_the_last_chips() {
        let with = |bounties: &str| {
            payoffs(&format!("[game]\nstacks = [10, 30, 100]\n[icm]\npayouts = [50, 30, 20]\nbounties = {bounties}"))
        };
        let (plain, bounty) = (with("[0, 0, 0]"), with("[4, 6, 9]"));
        let gain = |strength: &[u16]| {
            let t = terminal(&[10_000, 30_000, 30_000], 0, FLOP);
            let (a, b) = (plain.settle(&t, &strengths(strength)), bounty.settle(&t, &strengths(strength)));
            [0, 1, 2].map(|p| ((b[p] - a[p]) * 1e6).round() / 1e6)
        };
        // The shortest stack wins the main pot, so only the second is out, to the third.
        assert_eq!(gain(&[9, 3, 5]), [0.0, 0.0, 6.0]);
        assert_eq!(gain(&[1, 3, 5]), [0.0, 0.0, 10.0]);
        // The main pot is split: both take half of the first player's bounty.
        assert_eq!(gain(&[1, 5, 5]), [0.0, 2.0, 2.0]);
        // The third player keeps chips and stays in.
        assert_eq!(gain(&[1, 5, 3]), [0.0, 4.0, 0.0]);
    }

    /// Under ICM, chips lost cost more than the same number of chips won.
    #[test]
    fn icm_creates_risk_premium() {
        let p = payoffs("[game]\nstacks = [20, 20, 20]\n[icm]\npayouts = [50, 30, 20]");
        let t = terminal(&[20_000, 20_000, 0], 0b100, FLOP);
        let win = p.settle(&t, &strengths(&[2, 1, 0]));
        let lose = p.settle(&t, &strengths(&[1, 2, 0]));
        assert!(-lose[0] > win[0] * 1.2);
        // The player who stayed out profits from the bust.
        assert!(win[2] > 0.0);
    }
}
