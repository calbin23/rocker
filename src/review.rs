//! Judging a hand that was played: what else its player could have done, and what that would have
//! been worth. See [`crate::config::PlayedConfig`].

use crate::betting::PREFLOP;
use crate::cards::*;
use crate::config::Config;
use crate::solve::Solution;
use crate::tree::NodeKind;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Time for estimating what a hand is worth at one decision, if the solve does not know it.
const EFFORT: Duration = Duration::from_millis(1200);
/// The least weight in the range of the player who is judged that the hand they really held gets
/// in a spot, compared with their most frequent hands.
const HELD: f32 = 0.01;

/// What a solve says about a hand that was played.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Judged {
    /// Everything that somebody did.
    pub steps: Vec<Step>,
    pub decisions: Vec<Decision>,
}

/// A step of the line that was played.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub street: u8,
    pub player: usize,
    /// Position of the action among those of the node.
    pub action: usize,
}

/// A decision of the player who is judged.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Decision {
    /// Which step of the line it is, from 0, and its node.
    pub step: usize,
    pub node: usize,
    pub street: u8,
    /// In big blinds, like all amounts here.
    pub pot: f64,
    /// What the player could do, and which of it they did.
    pub options: Vec<Choice>,
    pub played: usize,
    /// How often the solver gets here with the hand, compared with the hands that it gets here with
    /// most often.
    pub share: f32,
    /// Roughly how often the others would have played as they did so far, if they were the solver.
    pub others: f64,
    /// Typical standard error of the values.
    pub error: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Choice {
    pub kind: String,
    pub label: String,
    /// Chips that it adds.
    pub amount: f64,
    /// How often the solver does it with the hand that was held.
    pub frequency: f32,
    /// What it is worth with that hand from here on, so that folding is worth zero; with prizes
    /// the change since the start of the hand. Missing if it is unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ev: Option<f32>,
}

/// The two cards of the player who is judged.
fn held(config: &Config) -> Result<Option<usize>, String> {
    let Some(played) = config.played.as_ref().filter(|p| !p.hand.is_empty()) else { return Ok(None) };
    match parse_cards(&played.hand)?[..] {
        [a, b] => Ok(Some(combo_index(a, b))),
        _ => Err(format!("[played] '{}' is not a hand of two cards", played.hand)),
    }
}

impl Solution {
    /// Judges every decision of the player that the configuration names on the line that was
    /// played. Does nothing if it does not tell who that is, or what they held.
    pub fn judge(&mut self, stop: &(dyn Fn() -> bool + Sync)) -> Result<(), String> {
        self.judged = None;
        let (Some(player), Some(combo)) = (self.tree.rules.judged, held(&self.config)?) else { return Ok(()) };
        let board = self.config.played.as_ref().map_or(Ok(Vec::new()), |p| parse_cards(&p.board))?;
        // Before the flop only the kind of hand matters. What sets the suits apart there is chance.
        let class: Vec<usize> = (0..NUM_COMBOS).filter(|&c| COMBO_CLASS[c] == COMBO_CLASS[combo]).collect();
        let line = self.tree.line.clone();
        let mut judged = Judged::default();
        for (step, &(node, child)) in line.iter().enumerate() {
            let (node, at) = (node as usize, &self.tree.nodes[node as usize]);
            let action = (child - at.first_child) as usize;
            judged.steps.push(Step { street: at.street, player: at.player as usize, action });
            if at.player as usize != player {
                continue;
            }
            let (street, played) = (at.street, action);
            let same: &[usize] = if street == PREFLOP { &class } else { &[combo] };
            let mean = |row: &[f32]| {
                let known: Vec<f32> = same.iter().filter_map(|&c| row.get(c).copied()).filter(|x| x.is_finite()).collect();
                (!known.is_empty()).then(|| known.iter().sum::<f32>() / known.len() as f32)
            };
            let view = self.view_until(node, &board, EFFORT, stop)?;
            if stop() {
                return Ok(());
            }
            let reach = &view.seats[player].reach;
            let most = reach.iter().copied().fold(0.0, f32::max);
            let start = |p: usize| self.starting_combos(p);
            judged.decisions.push(Decision {
                step,
                node,
                street,
                pot: view.pot,
                options: (view.choices.iter())
                    .map(|c| Choice {
                        kind: c.option.kind.into(),
                        label: c.option.label.clone(),
                        amount: c.option.amount,
                        frequency: c.strategy[combo],
                        ev: mean(&c.hand_ev),
                    })
                    .collect(),
                played,
                share: if most > 0.0 { reach[combo] / most } else { 0.0 },
                others: (0..view.seats.len()).filter(|&p| p != player).map(|p| (view.seats[p].combos / start(p)).min(1.0)).product(),
                error: view.ev_error.unwrap_or(0.0) / (same.len() as f64).sqrt(),
            });
        }
        self.judged = Some(judged);
        Ok(())
    }

    /// The street after the line that was played, on the board that really came, as a spot of its
    /// own with the settings of another configuration. `None` if the hand is over by then, or
    /// nobody has chips left to bet.
    pub fn next_street(&self, settings: &Config) -> Result<Option<Config>, String> {
        let played = self.config.played.as_ref().ok_or("this solve is not about a hand that was played")?;
        let end = self.tree.line.last().map_or(0, |&(_, child)| child as usize);
        let at = &self.tree.nodes[end];
        if at.kind != NodeKind::Decision || at.street == PREFLOP {
            return Ok(None);
        }
        let mut spot = self.spot_at(end, &parse_cards(&played.board)?)?;
        spot.postflop = settings.postflop.clone();
        spot.abstraction = settings.abstraction;
        spot.solve = settings.solve.clone();
        spot.played = settings.played.clone();
        spot.validate()?;
        Ok(Some(spot))
    }

    /// Whoever is judged held what they held, even if they should have folded it long ago.
    pub(crate) fn keep_held(&self, player: usize, weights: &mut [f32; NUM_COMBOS]) {
        if let (Some(judged), Ok(Some(combo))) = (self.tree.rules.judged, held(&self.config))
            && judged == player
        {
            weights[combo] = weights[combo].max(HELD);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solved(toml: &str, steps: u64) -> Solution {
        let mut s = Solution::new(&Config::from_toml(toml).unwrap(), &|_| {}).unwrap();
        s.limits.steps = steps;
        while s.reached().is_none() {
            s.advance(Duration::from_millis(300), &|| false);
        }
        s
    }

    const RIVER: &str = "[spot]\nboard = \"Ks9s4d3h2c\"\npot = 6\nstacks = [9, 9]\nnames = [\"BB\", \"BTN\"]\n\
        ranges = [\"KK,99,QJs,T8s\", \"AK,KQ,AA,JTs\"]\n[postflop]\nbet = \"75%\"\n[solve]\nengine = \"sampling\"\n";

    #[test]
    fn mistakes_cost_what_they_cost() {
        let hand = "[played]\nline = \"x b4 a c\"\nplayer = \"BTN\"\nhand = \"AhKh\"\nboard = \"Ks9s4d3h2c\"\n";
        let mut s = solved(&format!("{RIVER}{hand}"), 60_000);
        s.judge(&|| false).unwrap();
        // The button bets, and calls the raise.
        let judged = s.judged.clone().unwrap();
        let [bet, call] = &judged.decisions[..] else { panic!("{judged:?}") };
        assert_eq!(judged.steps.iter().map(|s| s.player).collect::<Vec<_>>(), [0, 1, 0, 1]);
        assert_eq!((bet.step, call.step, call.street), (1, 3, 3));
        assert_eq!((&bet.options[bet.played].kind[..], &call.options[call.played].kind[..]), ("bet", "call"));
        assert_eq!((bet.options[bet.played].amount, bet.pot, call.pot), (4.0, 6.0, 19.0));
        // Folding is worth nothing. The big blind has sets and no reason to raise anything less.
        let ev = |d: &Decision, kind: &str| d.options.iter().find(|o| o.kind == kind).unwrap().ev.unwrap();
        assert!(ev(call, "fold") == 0.0 && ev(call, "call") < 5.0, "{call:?}");
        assert!(bet.others > 0.0 && bet.others <= 1.0 && call.others < bet.others);
        // Nothing happens without a player or a hand.
        let mut s = solved(&format!("{RIVER}[played]\nline = \"x\"\nplayer = \"BTN\"\n"), 1000);
        s.judge(&|| false).unwrap();
        assert!(s.judged.is_none());
    }

    #[test]
    fn every_street_is_a_spot_of_its_own() {
        let toml = "[game]\nstacks = [30, 30, 30]\nante = 0.1\n[preflop]\nopen = \"2.5bb\"\nmax_flop_players = 2\n[postflop]\nmax_raises = 0\n\
            [played]\nline = \"r2.2 c c\"\nplayer = \"SB\"\nhand = \"7c2d\"\nboard = \"KhTh4s4d\"\n";
        let mut s = solved(toml, 3000);
        s.judge(&|| false).unwrap();
        let judged = s.judged.clone().unwrap().decisions;
        assert_eq!((judged.len(), judged[0].step, judged[0].options.len()), (1, 1, 3));
        let settings = "[spot]\nboard = \"AsAdAc\"\npot = 1\nstacks = [1, 1]\nranges = [\"AA\", \"AA\"]\n[postflop]\nbet = [\"33%\"]\n\
            [played]\nline = \"x x b3\"\nplayer = \"BTN\"\n[solve]\nmax_deals = 1000";
        let spot = s.next_street(&Config::from_toml(settings).unwrap()).unwrap().unwrap();
        let found = spot.spot.as_ref().unwrap();
        assert_eq!((&found.board[..], &found.names[..], found.stacks.clone()), ("Kh Th 4s", &["SB".to_string(), "BB".into(), "BTN".into()][..], vec![27.7; 3]));
        assert!((found.pot - 6.9).abs() < 1e-9 && spot.solve.max_deals == 1000);
        // The small blind had a hand that nobody would call with.
        let small_blind = crate::range::Range::parse(&found.ranges[0]).unwrap();
        assert!(small_blind.weights[held(&s.config).unwrap().unwrap()] >= HELD);
        assert!(Solution::new(&spot, &|_| {}).unwrap().tree.line.len() == 3);
        // And so on, street by street.
        let mut flop = spot.clone();
        flop.played.as_mut().unwrap().line = "x x b3 c f".into();
        flop.played.as_mut().unwrap().board = "KhTh4s4d".into();
        let turn = solved(&flop.to_toml(), 1000).next_street(&Config::from_toml(settings).unwrap()).unwrap().unwrap().spot.unwrap();
        assert_eq!((&turn.board[..], &turn.names[..], turn.pot), ("Kh Th 4s 4d", &["SB".to_string(), "BTN".into()][..], 12.9));
        // There is none if everybody folds.
        let folded = solved(&toml.replace("r2.2 c c", "r2.2 f f"), 1000);
        assert!(folded.next_street(&Config::from_toml(settings).unwrap()).unwrap().is_none());
    }
}
