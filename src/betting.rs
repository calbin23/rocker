//! No-limit betting rules and the bet-size abstraction.

use crate::config::{Config, Limp, Size, SizeKind, Sizes, UNITS_PER_BB, position_names};

pub const MAX_PLAYERS: usize = 9;
pub const PREFLOP: u8 = 0;
pub const FLOP: u8 = 1;
pub const TURN: u8 = 2;
pub const RIVER: u8 = 3;
pub const STREET_NAMES: [&str; 4] = ["preflop", "flop", "turn", "river"];

/// A betting action. Amounts are the player's total bet on the current street.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Fold,
    Check,
    Call,
    Bet(i32),
    Raise(i32),
    AllIn(i32),
}

/// What follows an action.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    /// Somebody has to act (possibly on a new street).
    Decision,
    /// Everyone but one player has folded.
    FoldOut,
    /// The river betting is over, or nobody can bet any more, or the solve ends before the flop.
    Showdown,
}

/// A betting situation. All amounts are internal chips (1/1000 bb).
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub num_players: usize,
    pub street: u8,
    /// Chips behind.
    pub stack: [i32; MAX_PLAYERS],
    /// Live chips put in during the hand; antes and a spot's starting pot are in `dead`.
    pub committed: [i32; MAX_PLAYERS],
    /// The part of `committed` that was put in on this street.
    pub bet: [i32; MAX_PLAYERS],
    pub dead: i32,
    pub folded: u16,
    pub to_act: usize,
    /// Highest bet on this street.
    current_bet: i32,
    /// Increment of the last full bet or raise, the minimum for the next one.
    min_raise: i32,
    /// Bets and raises on this street, not counting blinds.
    num_raises: usize,
    /// Players who have acted since the last full bet or raise.
    acted: u16,
    /// Players who called the current bet (or limped).
    callers: usize,
    /// Last player to bet or raise on this or an earlier street.
    aggressor: Option<usize>,
    /// Players who put chips in voluntarily.
    voluntary: u16,
}

/// The rules of one configured game: starting state plus allowed actions.
#[derive(Clone, Debug)]
pub struct Rules {
    pub config: Config,
    pub num_players: usize,
    /// Stacks before blinds and antes.
    pub start_stacks: [i32; MAX_PLAYERS],
    pub first_street: u8,
    pub names: Vec<String>,
}

impl Rules {
    pub fn new(config: &Config) -> Result<Rules, String> {
        config.validate()?;
        let (stacks, first_street, names): (&[f64], u8, Vec<String>) = match (&config.game, &config.spot) {
            (Some(g), _) => {
                (&g.stacks, PREFLOP, position_names(g.stacks.len()).iter().map(|s| s.to_string()).collect())
            }
            (_, Some(s)) => {
                let n = s.stacks.len();
                let names = match n {
                    _ if !s.names.is_empty() => s.names.clone(),
                    2 => vec!["OOP".into(), "IP".into()],
                    _ => (1..=n).map(|i| format!("P{i}")).collect(),
                };
                let cards = crate::cards::parse_cards(&s.board)?.len();
                (&s.stacks, cards as u8 - 2, names)
            }
            _ => unreachable!("validated"),
        };
        let mut start_stacks = [0; MAX_PLAYERS];
        for (s, &v) in start_stacks.iter_mut().zip(stacks) {
            *s = config.to_units(v).max(1);
        }
        Ok(Rules { config: config.clone(), num_players: stacks.len(), start_stacks, first_street, names })
    }

    /// Players in acting order on a street.
    fn order(&self, street: u8) -> impl Iterator<Item = usize> + use<> {
        let n = self.num_players;
        // Preflop seats are listed in acting order. After the flop the blinds act first, except
        // that heads-up the small blind is the button and acts last.
        let first = match (&self.config.game, street) {
            (Some(_), s) if s > PREFLOP => if n == 2 { 1 } else { n - 2 },
            _ => 0,
        };
        (0..n).map(move |i| (first + i) % n)
    }

    /// Whether `a` acts after `b` from the flop on.
    fn in_position(&self, a: usize, b: usize) -> bool {
        let seat = |p| self.order(FLOP).position(|q| q == p).unwrap();
        seat(a) > seat(b)
    }

    pub fn initial_state(&self) -> State {
        let n = self.num_players;
        let mut s = State {
            num_players: n,
            street: self.first_street,
            stack: self.start_stacks,
            committed: [0; MAX_PLAYERS],
            bet: [0; MAX_PLAYERS],
            dead: 0,
            folded: 0,
            to_act: 0,
            current_bet: 0,
            min_raise: UNITS_PER_BB as i32,
            num_raises: 0,
            acted: 0,
            callers: 0,
            aggressor: None,
            voluntary: 0,
        };
        if let Some(g) = &self.config.game {
            let blinds = [(n - 2, g.blinds[0]), (n - 1, g.blinds[1])];
            for p in 0..n {
                let ante = self.config.to_units(g.ante).min(s.stack[p]);
                s.stack[p] -= ante;
                s.dead += ante;
            }
            for (p, blind) in blinds {
                s.put_in(p, self.config.to_units(blind));
            }
            let bb_ante = self.config.to_units(g.bb_ante).min(s.stack[n - 1]);
            s.stack[n - 1] -= bb_ante;
            s.dead += bb_ante;
            // The full big blind has to be matched even if its poster is short.
            s.current_bet = UNITS_PER_BB as i32;
        } else if let Some(spot) = &self.config.spot {
            s.dead = self.config.to_units(spot.pot);
        }
        s
    }

    /// First decision of the hand, or how it ends if there is none.
    pub fn start(&self) -> (State, Outcome) {
        let mut s = self.initial_state();
        let outcome = self.advance(&mut s, None);
        (s, outcome)
    }

    /// Moves `to_act` to the next player who has a decision, dealing new streets as needed.
    /// `last` is the player who just acted (`None` at the start of the hand).
    fn advance(&self, s: &mut State, last: Option<usize>) -> Outcome {
        if s.active().count_ones() == 1 {
            return Outcome::FoldOut;
        }
        let mut last = last;
        loop {
            let with_chips = s.players(s.active()).filter(|&p| s.stack[p] > 0).count();
            let order: Vec<usize> = self.order(s.street).collect();
            let start = last.map_or(0, |p| order.iter().position(|&q| q == p).unwrap() + 1);
            let next = (0..order.len()).map(|i| order[(start + i) % order.len()]).find(|&p| {
                let owes = s.bet[p] < s.current_bet;
                let may_open = s.acted >> p & 1 == 0 && with_chips > 1;
                s.active() >> p & 1 == 1 && s.stack[p] > 0 && (owes || may_open)
            });
            if let Some(p) = next {
                s.to_act = p;
                return Outcome::Decision;
            }
            let last_street = s.street == RIVER || s.street == PREFLOP && self.config.preflop.only;
            if last_street || with_chips <= 1 {
                return Outcome::Showdown;
            }
            // Whoever bet last leads the next street, but not beyond one that is checked through.
            if s.num_raises == 0 {
                s.aggressor = None;
            }
            s.street += 1;
            s.bet = [0; MAX_PLAYERS];
            s.current_bet = 0;
            s.min_raise = UNITS_PER_BB as i32;
            s.num_raises = 0;
            s.acted = 0;
            s.callers = 0;
            last = None;
        }
    }

    /// Applies an action of the player to act.
    pub fn apply(&self, state: &State, action: Action) -> (State, Outcome) {
        let mut s = state.clone();
        let p = s.to_act;
        match action {
            Action::Fold => s.folded |= 1 << p,
            Action::Check => {}
            Action::Call => {
                let owed = s.current_bet - s.bet[p];
                s.put_in(p, owed);
                s.callers += 1;
                s.voluntary |= 1 << p;
            }
            Action::Bet(to) | Action::Raise(to) | Action::AllIn(to) => {
                s.put_in(p, to - s.bet[p]);
                let increment = to - s.current_bet;
                // A short all-in does not reopen the betting for players who already acted.
                if increment >= s.min_raise || s.num_raises == 0 && s.current_bet == 0 {
                    s.min_raise = increment.max(s.min_raise);
                    s.acted = 0;
                }
                s.current_bet = to;
                s.num_raises += 1;
                s.callers = 0;
                s.aggressor = Some(p);
                s.voluntary |= 1 << p;
            }
        }
        s.acted |= 1 << p;
        let outcome = self.advance(&mut s, Some(p));
        (s, outcome)
    }

    /// Actions of the player to act under the configured abstraction, in ascending order of
    /// aggression. There is always at least one.
    pub fn actions(&self, s: &State) -> Vec<Action> {
        let p = s.to_act;
        let owed = s.current_bet - s.bet[p];
        let mut actions = Vec::new();
        if owed > 0 {
            actions.push(Action::Fold);
            if s.street != PREFLOP || self.may_call_preflop(s) {
                actions.push(Action::Call);
            }
        } else {
            actions.push(Action::Check);
        }

        let someone_can_respond = s.players(s.active()).any(|q| q != p && s.stack[q] > 0);
        let closed_to_raises = s.acted >> p & 1 == 1;
        if s.stack[p] > owed && someone_can_respond && !closed_to_raises {
            let (sizes, allow_all_in) = if s.street == PREFLOP { self.preflop_sizes(s) } else { self.postflop_sizes(s) };
            actions.extend(self.resolve_sizes(s, &sizes, allow_all_in));
        }
        actions
    }

    fn may_call_preflop(&self, s: &State) -> bool {
        let cfg = &self.config.preflop;
        let p = s.to_act;
        let owed = s.current_bet - s.bet[p];
        let facing_all_in = s.aggressor.is_some_and(|a| s.stack[a] == 0) || owed >= s.stack[p];
        if facing_all_in {
            return true;
        }
        if s.num_raises == 0 {
            let is_sb = p == self.num_players - 2;
            if !(cfg.limp == Limp::All || cfg.limp == Limp::Sb && is_sb) {
                return false;
            }
        } else if s.voluntary >> p & 1 == 0 && s.num_raises > cfg.cold_call_raises {
            return false;
        }
        // Players already committed to seeing the flop: the raiser (or the big blind in a
        // limped pot) and everybody who called.
        s.callers + 2 <= cfg.max_flop_players
    }

    fn preflop_sizes(&self, s: &State) -> (Sizes, bool) {
        let cfg = &self.config.preflop;
        let p = s.to_act;
        let oop = s.aggressor.is_some_and(|a| !self.in_position(p, a));
        let pick = |ip: &Sizes, oop_sizes: &Option<Sizes>| match oop_sizes {
            Some(o) if oop => o.clone(),
            _ => ip.clone(),
        };
        let sizes = match s.num_raises {
            0 => cfg.open_by_position.get(&self.names[p]).unwrap_or(&cfg.open).clone(),
            1 => pick(&cfg.threebet, &cfg.threebet_oop),
            2 => pick(&cfg.fourbet, &cfg.fourbet_oop),
            _ => cfg.fivebet.clone(),
        };
        let effective = self.max_to(s);
        (sizes, effective as f64 <= cfg.allin_below * UNITS_PER_BB)
    }

    fn postflop_sizes(&self, s: &State) -> (Sizes, bool) {
        let cfg = &self.config.postflop;
        let street = [&cfg.flop, &cfg.turn, &cfg.river][s.street as usize - 1];
        let multiway = (s.active().count_ones() > 2).then_some(&cfg.multiway);
        let p = s.to_act;
        let max_raises =
            multiway.and_then(|m| m.max_raises).or(street.max_raises).unwrap_or(cfg.max_raises);
        let sizes = if s.num_raises > max_raises {
            return (Sizes::default(), false);
        } else if s.num_raises > 0 {
            multiway.and_then(|m| m.raise.as_ref()).or(street.raise.as_ref()).unwrap_or(&cfg.raise).clone()
        } else {
            let bet = multiway.and_then(|m| m.bet.as_ref()).or(street.bet.as_ref()).unwrap_or(&cfg.bet);
            // Betting into the last player to bet on the previous street, who has yet to act.
            let donk = s.aggressor.is_some_and(|a| {
                a != p && s.active() >> a & 1 == 1 && s.stack[a] > 0 && self.in_position(a, p)
            });
            let donk_sizes = multiway.and_then(|m| m.donk.as_ref()).or(street.donk.as_ref()).or(cfg.donk.as_ref());
            match donk_sizes {
                Some(d) if donk => {
                    if d.0.is_empty() {
                        return (Sizes::default(), false);
                    }
                    d.clone()
                }
                _ => bet.clone(),
            }
        };
        let owed = s.current_bet - s.bet[p];
        let behind = (self.max_to(s) - s.current_bet) as f64;
        (sizes, behind <= cfg.allin_spr * (s.pot() + owed) as f64)
    }

    /// Largest useful bet: more than the biggest opposing stack cannot be called.
    fn max_to(&self, s: &State) -> i32 {
        let p = s.to_act;
        let covered = s.players(s.active()).filter(|&q| q != p).map(|q| s.bet[q] + s.stack[q]).max().unwrap_or(0);
        covered.min(s.bet[p] + s.stack[p])
    }

    fn resolve_sizes(&self, s: &State, sizes: &Sizes, allow_all_in: bool) -> Vec<Action> {
        let p = s.to_act;
        let bb = UNITS_PER_BB;
        let owed = s.current_bet - s.bet[p];
        let max_to = self.max_to(s);
        if max_to <= s.current_bet {
            return Vec::new();
        }
        let pot = (s.pot() + owed) as f64;
        let threshold = if s.street == PREFLOP {
            self.config.preflop.allin_threshold
        } else {
            self.config.postflop.allin_threshold
        };
        let mut targets: Vec<i32> = Vec::new();
        for &Size { kind, per_caller } in &sizes.0 {
            let callers = s.callers as f64;
            let current = s.current_bet as f64;
            let to = match kind {
                SizeKind::Pot(f) => current + (f + per_caller * callers) * pot,
                SizeKind::Multiple(x) => (x + per_caller * callers) * current,
                SizeKind::BigBlinds(b) => (b + per_caller * callers) * bb,
                SizeKind::Geometric(streets) => {
                    let streets = streets.unwrap_or((RIVER - s.street.max(FLOP)) as u32 + 1);
                    let behind = (max_to - s.current_bet) as f64;
                    let growth = ((pot + 2.0 * behind) / pot).powf(1.0 / streets as f64);
                    current + (growth - 1.0) / 2.0 * pot
                }
                SizeKind::AllIn => max_to as f64,
            };
            let min_to = s.current_bet + s.min_raise;
            let to = (to.round() as i32).max(min_to);
            let share = (to - s.bet[p]) as f64 / (max_to - s.bet[p]) as f64;
            targets.push(if share >= threshold { max_to } else { to });
        }
        if allow_all_in {
            targets.push(max_to);
        }
        targets.sort_unstable();
        targets.dedup();
        targets
            .into_iter()
            .map(|to| {
                if to >= max_to {
                    Action::AllIn(max_to)
                } else if s.current_bet == 0 {
                    Action::Bet(to)
                } else {
                    Action::Raise(to)
                }
            })
            .collect()
    }

    /// Describes an action the way a player would, e.g. `bet 4.5bb (75%)`.
    pub fn describe(&self, s: &State, action: Action) -> String {
        let in_bb = |v: i32| format_bb(v);
        let owed = (s.current_bet - s.bet[s.to_act]).min(s.stack[s.to_act]);
        let share = |to: i32| (to - s.current_bet) as f64 / (s.pot() + owed) as f64 * 100.0;
        match action {
            Action::Fold => "fold".into(),
            Action::Check => "check".into(),
            Action::Call => format!("call {}bb", in_bb(owed)),
            Action::Bet(to) => format!("bet {}bb ({:.0}%)", in_bb(to), share(to)),
            Action::Raise(to) if s.street == PREFLOP => format!("raise {}bb", in_bb(to)),
            Action::Raise(to) => format!("raise {}bb ({:.0}%)", in_bb(to), share(to)),
            Action::AllIn(to) => format!("all-in {}bb", in_bb(to)),
        }
    }
}

/// Formats internal chips as big blinds without trailing zeros.
pub fn format_bb(units: i32) -> String {
    let text = format!("{:.3}", units as f64 / UNITS_PER_BB);
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

impl State {
    fn put_in(&mut self, p: usize, amount: i32) {
        let amount = amount.min(self.stack[p]);
        self.stack[p] -= amount;
        self.bet[p] += amount;
        self.committed[p] += amount;
    }

    /// Everything in the middle, including bets on the current street.
    pub fn pot(&self) -> i32 {
        self.dead + self.committed[..self.num_players].iter().sum::<i32>()
    }

    /// Bit mask of players who have not folded.
    pub fn active(&self) -> u16 {
        !self.folded & ((1 << self.num_players) - 1)
    }

    pub fn players(&self, mask: u16) -> impl Iterator<Item = usize> + use<> {
        (0..self.num_players).filter(move |p| mask >> p & 1 == 1)
    }

    pub fn to_call(&self) -> i32 {
        (self.current_bet - self.bet[self.to_act]).min(self.stack[self.to_act])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(toml: &str) -> Rules {
        Rules::new(&Config::from_toml(toml).unwrap()).unwrap()
    }

    fn play(r: &Rules, actions: &[Action]) -> (State, Outcome) {
        let mut cur = r.start();
        for &a in actions {
            assert_eq!(cur.1, Outcome::Decision);
            cur = r.apply(&cur.0, a);
        }
        cur
    }

    #[test]
    fn blinds_and_order() {
        let r = rules("[game]\nstacks = [100, 100, 100]\nante = 0.1\n[preflop]\nlimp = \"all\"");
        let (s, _) = r.start();
        assert_eq!((s.to_act, s.pot()), (0, 1800));
        // Button limps, small blind completes, big blind checks: the small blind leads the flop.
        let (s, o) = play(&r, &[Action::Call, Action::Call, Action::Check]);
        assert_eq!((o, s.street, s.to_act, s.pot()), (Outcome::Decision, FLOP, 1, 3300));
    }

    #[test]
    fn heads_up_button_acts_last_postflop() {
        let r = rules("[game]\nstacks = [50, 50]");
        let (s, _) = r.start();
        assert_eq!(s.to_act, 0);
        let (s, _) = play(&r, &[Action::Call, Action::Check]);
        assert_eq!((s.street, s.to_act), (FLOP, 1));
    }

    #[test]
    fn folding_ends_the_hand() {
        let r = rules("[game]\nstacks = [100, 100, 100]");
        let (s, o) = play(&r, &[Action::Fold, Action::Fold]);
        assert_eq!((o, s.active()), (Outcome::FoldOut, 0b100));
    }

    #[test]
    fn short_all_in_does_not_reopen_the_betting() {
        let r = rules("[game]\nstacks = [100, 3.5, 100]\n[preflop]\nopen = \"3bb\"");
        let open = Action::Raise(3000);
        let (s, _) = play(&r, &[open, Action::AllIn(3500), Action::Call]);
        // The opener owes half a blind but may not raise again.
        assert_eq!((s.to_act, s.to_call()), (0, 500));
        assert_eq!(r.actions(&s), [Action::Fold, Action::Call]);
        // With everyone in, only two players have chips left, so betting continues.
        let (s, o) = r.apply(&s, Action::Call);
        assert_eq!((o, s.street, s.to_act), (Outcome::Decision, FLOP, 2));
    }

    #[test]
    fn all_in_and_call_goes_to_showdown() {
        let r = rules("[game]\nstacks = [10, 10]");
        let (s, o) = play(&r, &[Action::AllIn(10_000), Action::Call]);
        assert_eq!((o, s.street, s.pot()), (Outcome::Showdown, PREFLOP, 20_000));
        // Betting is capped at what the opponent can call.
        let r = rules("[game]\nstacks = [100, 10]\n[preflop]\nopen = \"allin\"");
        assert!(r.actions(&r.start().0).contains(&Action::AllIn(10_000)));
    }

    #[test]
    fn a_hand_can_end_before_the_flop() {
        let r = rules("[game]\nstacks = [100, 100, 100]\n[preflop]\nonly = true");
        let raised = [Action::Raise(2500), Action::Call];
        assert_eq!(play(&r, &raised).1, Outcome::Decision);
        let (s, o) = play(&r, &[raised[0], raised[1], Action::Call]);
        assert_eq!((o, s.street, s.pot()), (Outcome::Showdown, PREFLOP, 7500));
        // Nobody is all-in: the chips that are left stay where they are.
        assert_eq!(s.stack[..3], [97_500; 3]);
        assert_eq!(play(&r, &[Action::Fold, Action::Fold]).1, Outcome::FoldOut);
        // It says nothing about a spot, which starts later.
        let spot = "[spot]\nboard = \"AsKd2c\"\npot = 10\nstacks = [95, 95]\nranges = [\"AA\", \"KK\"]\n[preflop]\nonly = true";
        assert_eq!(play(&rules(spot), &[Action::Check, Action::Check]).0.street, TURN);
    }

    #[test]
    fn sizes_follow_the_configuration() {
        let r = rules("[spot]\nboard = \"AsKd2c\"\npot = 10\nstacks = [95, 95]\nranges = [\"AA\", \"KK\"]\n[postflop]\nbet = [\"50%\", \"geo\"]\nraise = \"100%\"");
        let (s, _) = r.start();
        // Geometric over three streets: 10 * g^3 = 200, bet = (g - 1) / 2 of the pot.
        let geo = ((20f64.powf(1.0 / 3.0) - 1.0) / 2.0 * 10_000.0).round() as i32;
        assert_eq!(r.actions(&s), [Action::Check, Action::Bet(5000), Action::Bet(geo)]);
        let (s, _) = r.apply(&s, Action::Bet(5000));
        // Pot after calling is 20, so a pot-sized raise is to 25.
        assert_eq!(r.actions(&s), [Action::Fold, Action::Call, Action::Raise(25_000)]);
        let (s, _) = r.apply(&s, Action::Raise(25_000));
        // The next pot-sized raise (to 85) is most of the stack and becomes all-in.
        assert_eq!(r.actions(&s), [Action::Fold, Action::Call, Action::AllIn(95_000)]);
    }

    #[test]
    fn preflop_call_limits() {
        let r = rules("[game]\nstacks = [100, 100, 100, 100]\n[preflop]\nmax_flop_players = 2\nlimp = \"none\"");
        let (s, _) = r.start();
        assert!(!r.actions(&s).contains(&Action::Call));
        let (s, _) = play(&r, &[Action::Raise(2500)]);
        assert!(r.actions(&s).contains(&Action::Call));
        let (s, _) = play(&r, &[Action::Raise(2500), Action::Call]);
        assert!(!r.actions(&s).contains(&Action::Call));
        // Facing a three-bet only the opener may flat.
        let (s, _) = play(&r, &[Action::Raise(2500), Action::Raise(7500)]);
        assert!(!r.actions(&s).contains(&Action::Call));
        let (s, _) = play(&r, &[Action::Raise(2500), Action::Raise(7500), Action::Fold, Action::Fold]);
        assert!(r.actions(&s).contains(&Action::Call));
    }

    #[test]
    fn donk_bets_can_be_disabled() {
        let r = rules("[game]\nstacks = [100, 100]\n[postflop]\ndonk = []");
        let (s, _) = play(&r, &[Action::Raise(2500), Action::Call]);
        assert_eq!((s.street, s.to_act), (FLOP, 1));
        assert_eq!(r.actions(&s), [Action::Check]);
        let (s, _) = r.apply(&s, Action::Check);
        assert_eq!(r.actions(&s).len(), 2);
        // Nobody led the flop, so the turn is open to everybody.
        let (turn, _) = r.apply(&s, Action::Check);
        assert_eq!((turn.street, turn.to_act), (TURN, 1));
        assert_eq!(r.actions(&turn).len(), 2);
        // Somebody did, until the turn is checked through.
        let bet = r.actions(&s)[1];
        let (s, _) = r.apply(&r.apply(&s, bet).0, Action::Call);
        assert_eq!((s.street, r.actions(&s)), (TURN, vec![Action::Check]));
        let (s, _) = r.apply(&r.apply(&s, Action::Check).0, Action::Check);
        assert_eq!((s.street, s.to_act), (RIVER, 1));
        assert_eq!(r.actions(&s).len(), 2);
    }
}
