//! What the players hold, do and expect at one point of a solved hand, in the terms people use.

use crate::betting::{Action, PREFLOP, State, format_bb};
use crate::cards::*;
use crate::category::categorize;
use crate::config::{Config, SpotConfig, UNITS_PER_BB};
use crate::equity::hand_equities;
use crate::range::Range;
use crate::solve::{Solution, Solver, dispatch};
use crate::tree::NodeKind;
use rayon::prelude::*;
use serde::{Serialize, Serializer};
use std::time::{Duration, Instant};

/// A value per combo.
pub type PerCombo = Vec<f32>;

#[derive(Clone, Debug, Serialize)]
pub struct View {
    pub node: usize,
    pub kind: Kind,
    pub street: u8,
    pub board: Vec<String>,
    /// Everything in the middle, in big blinds like all amounts here.
    pub pot: f64,
    /// Who has to act, unless the hand is over.
    pub player: Option<usize>,
    pub to_call: f64,
    /// Roughly how often play gets here, not counting which cards come.
    pub probability: f64,
    pub seats: Vec<Seat>,
    pub choices: Vec<Choice>,
    /// All decisions that led here.
    pub history: Vec<Step>,
    /// The decisions that follow on this street if everybody checks, or folds to a bet.
    pub ahead: Vec<Step>,
    /// `bb` or `prize`.
    pub unit: &'static str,
    /// Typical standard error of the hand values, if they were sampled.
    pub ev_error: Option<f64>,
    /// Made hand and draw of every combo that is possible on the board, as positions in
    /// [`Made::ALL`] and [`Draw::ALL`]; [`IMPOSSIBLE`] for the rest. Empty before the flop.
    pub made: Vec<u8>,
    pub draws: Vec<u8>,
}

pub const IMPOSSIBLE: u8 = u8::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Decision,
    /// Everybody but one player has folded.
    Folded,
    /// The betting is over; the hands are compared once all cards are out.
    Showdown,
}

#[derive(Clone, Debug, Serialize)]
pub struct Seat {
    pub name: String,
    pub stack: f64,
    /// Put in on this street, and in the whole hand.
    pub bet: f64,
    pub invested: f64,
    pub folded: bool,
    /// How many hands the player gets here with, each counted by how often it does.
    pub combos: f64,
    /// Expected value and share of the pot over all these hands.
    pub ev: Option<f64>,
    pub equity: Option<f64>,
    /// How often each hand is held and played to here. Empty for players who have folded.
    #[serde(serialize_with = "digits")]
    pub reach: PerCombo,
    /// In big blinds won from here on, so folding is worth zero; under ICM, the change in prize
    /// money since the start of the hand. Zero for hands that the player did not start with, and
    /// null in the output for those whose value is unknown, for example because nobody else plays
    /// anything like this.
    #[serde(serialize_with = "digits")]
    pub hand_ev: PerCombo,
    /// Share of the pot if there were no more bets, or null.
    #[serde(serialize_with = "digits")]
    pub hand_equity: PerCombo,
}

#[derive(Clone, Debug, Serialize)]
pub struct Choice {
    #[serde(flatten)]
    pub option: Offer,
    /// Over all hands of the player.
    pub frequency: f64,
    /// Value of the hands that are played this way.
    pub ev: Option<f64>,
    #[serde(serialize_with = "digits")]
    pub strategy: PerCombo,
    /// Value of the action for every hand, in the unit of [`Seat::hand_ev`].
    #[serde(serialize_with = "digits")]
    pub hand_ev: PerCombo,
}

/// An action that is possible somewhere.
#[derive(Clone, Debug, Serialize)]
pub struct Offer {
    pub node: usize,
    /// Cards on the table at that node; there may be some to deal first.
    pub cards: usize,
    pub kind: &'static str,
    pub label: String,
    /// Chips that the action puts in, on top of what is there already.
    pub amount: f64,
    /// Size of a bet or raise as a share of the pot after calling.
    pub share: Option<f64>,
}

/// A decision on the way to the current one.
#[derive(Clone, Debug, Serialize)]
pub struct Step {
    pub node: usize,
    pub player: usize,
    pub street: u8,
    pub pot: f64,
    pub stack: f64,
    pub options: Vec<Offer>,
    /// The option that was taken.
    pub chosen: usize,
}

/// Strategy at a decision for one card or flop that may have come.
#[derive(Clone, Debug, Serialize)]
pub struct Runout {
    pub cards: Vec<String>,
    /// Number of equivalent boards.
    pub weight: u32,
    pub frequencies: Vec<f64>,
    /// Expected value and equity of the player to act.
    pub ev: Option<f64>,
    pub equity: Option<f64>,
}

/// Five significant digits are plenty and keep the output small. Unknown values become null.
fn digits<S: Serializer>(values: &[f32], s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(values.iter().map(|&x| match x {
        0.0 => Some(0.0),
        _ if !x.is_finite() => None,
        _ => {
            let scale = 10f64.powi(4 - (x.abs() as f64).log10().floor() as i32);
            Some((x as f64 * scale).round() / scale)
        }
    }))
}

fn bb(units: i32) -> f64 {
    units as f64 / UNITS_PER_BB
}

/// Weighted mean of all known values, if there is any weight on them.
fn mean(values: &[f32], weights: &[f64]) -> Option<f64> {
    let known = values.iter().zip(weights).filter(|(v, w)| **w > 0.0 && v.is_finite());
    let (sum, total) = known.fold((0.0, 0.0), |s, (&v, &w)| (s.0 + v as f64 * w, s.1 + w));
    (total > 0.0).then(|| sum / total)
}

/// How likely a player is to hold each hand at a node given what the others may hold.
fn likelihood(player: usize, others: impl IntoIterator<Item = usize>, reach: &[PerCombo]) -> Vec<f64> {
    let mut weights: Vec<f64> = reach[player].iter().map(|&r| r as f64).collect();
    for other in others.into_iter().filter(|&q| q != player) {
        let r = &reach[other];
        let (mut all, mut with) = (0.0f64, [0.0f64; NUM_CARDS]);
        for (c, &r) in r.iter().enumerate().filter(|(_, r)| **r > 0.0) {
            all += r as f64;
            COMBOS[c].iter().for_each(|&card| with[card as usize] += r as f64);
        }
        if all == 0.0 {
            continue;
        }
        for (c, w) in weights.iter_mut().enumerate() {
            let [a, b] = COMBOS[c].map(usize::from);
            *w *= ((all - with[a] - with[b] + r[c] as f64) / all).max(0.0);
        }
    }
    weights
}

/// How long hand values may be estimated for, if they are not known.
#[derive(Clone, Copy)]
struct Effort<'a> {
    time: Duration,
    /// Cuts the estimate short.
    stop: &'a (dyn Fn() -> bool + Sync),
}

/// Raw numbers from either engine. Values are payoffs since the start of the hand.
struct Numbers {
    /// `[player][combo]`
    reach: Vec<PerCombo>,
    /// `[action][combo]`
    strategy: Vec<PerCombo>,
    action_ev: Vec<PerCombo>,
    /// Empty where unknown.
    ev: Vec<PerCombo>,
    equity: Vec<PerCombo>,
    error: Option<f64>,
}

impl Solution {
    /// How many cards are on the table at a node.
    pub fn cards_at(&self, node: usize) -> usize {
        match self.tree.nodes[node].street {
            PREFLOP => 0,
            street => street as usize + 2,
        }
    }

    /// Checks that `board` can lie at a node, and cuts off what comes later.
    fn board_at<'a>(&self, node: usize, board: &'a [Card]) -> Result<&'a [Card], String> {
        let (start, needed) = (self.starting_board(), self.cards_at(node));
        if !start.iter().zip(board).all(|(a, b)| a == b) || cards_mask(board).count_ones() as usize != board.len() {
            return Err(format!("the board has to start with {}", cards_to_string(&start)));
        }
        if board.len() < needed {
            let street = crate::betting::STREET_NAMES[self.tree.nodes[node].street as usize];
            return Err(format!("this line reaches the {street}, which needs {needed} cards on the board, not {}", board.len()));
        }
        Ok(&board[..needed])
    }

    /// Everything about a node. The sampling engine only estimates what hands are worth if it is
    /// given some time for it.
    pub fn view(&self, node: usize, board: &[Card], effort: Duration) -> Result<View, String> {
        self.view_until(node, board, effort, &|| false)
    }

    /// As [`Self::view`], but the estimates are cut short once `stop` says so.
    pub fn view_until(
        &self,
        node: usize,
        board: &[Card],
        effort: Duration,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<View, String> {
        self.look(node, board, Some(Effort { time: effort, stop }))
    }

    /// As [`Self::view`], but without values and equities. What is left is there at once.
    pub fn strategy(&self, node: usize, board: &[Card]) -> Result<View, String> {
        self.look(node, board, None)
    }

    fn look(&self, node: usize, board: &[Card], effort: Option<Effort>) -> Result<View, String> {
        let at = self.tree.nodes.get(node).ok_or("there is no such node")?;
        let board = self.board_at(node, board)?;
        let state = self.tree.state_at(node);
        let players = self.tree.rules.num_players;
        let active: Vec<usize> = state.players(state.active()).collect();
        let decision = at.kind == NodeKind::Decision;
        let numbers = self.numbers(node, board, &active, effort)?;

        let start = self.tree.rules.start_stacks;
        let invested = |p: usize| bb(start[p] - state.stack[p]);
        // Under ICM the value of chips that are gone cannot be told apart from the rest.
        let sunk = |p: usize| if self.payoffs.is_icm() { 0.0 } else { invested(p) as f32 };
        let ranges: Vec<PerCombo> = (0..players).map(|p| self.starting_reach(p)).collect();
        let live = |p: usize, c: usize| ranges[p][c] > 0.0 && COMBO_MASKS[c] & cards_mask(board) == 0;
        let shifted = |p: usize, row: &PerCombo| -> PerCombo {
            row.iter().enumerate().map(|(c, v)| if live(p, c) { v + sunk(p) } else { 0.0 }).collect()
        };
        let weights: Vec<Vec<f64>> = (0..players)
            .map(|p| if active.contains(&p) { likelihood(p, 0..players, &numbers.reach) } else { Vec::new() })
            .collect();
        // Equity is a matter between those who are left, also when it comes to blockers.
        let share = |p: usize, row: &PerCombo| mean(row, &likelihood(p, active.iter().copied(), &numbers.reach));
        let known = |rows: &[PerCombo], p: usize| rows.get(p).filter(|r| !r.is_empty()).cloned();

        let seats = (0..players)
            .map(|p| {
                let here = active.contains(&p);
                let hand_ev = known(&numbers.ev, p).map(|row| shifted(p, &row));
                let hand_equity = known(&numbers.equity, p);
                Seat {
                    name: self.tree.rules.names[p].clone(),
                    stack: bb(state.stack[p]),
                    bet: bb(state.bet[p]),
                    invested: invested(p),
                    folded: !here,
                    combos: numbers.reach[p].iter().map(|&r| r as f64).sum(),
                    ev: hand_ev.as_ref().and_then(|row| mean(row, &weights[p])),
                    equity: hand_equity.as_ref().and_then(|row| share(p, row)),
                    reach: if here { numbers.reach[p].clone() } else { Vec::new() },
                    hand_ev: hand_ev.unwrap_or_default(),
                    hand_equity: hand_equity.unwrap_or_default(),
                }
            })
            .collect();

        let player = decision.then_some(state.to_act);
        let choices = match player {
            None => Vec::new(),
            Some(p) => (self.offers(node, &state).into_iter().enumerate())
                .map(|(a, option)| {
                    let strategy = numbers.strategy[a].clone();
                    let played: Vec<f64> = weights[p].iter().zip(&strategy).map(|(w, &s)| w * s as f64).collect();
                    let hand_ev = known(&numbers.action_ev, a).map(|row| shifted(p, &row));
                    Choice {
                        option,
                        frequency: mean(&strategy, &weights[p]).unwrap_or(0.0),
                        ev: hand_ev.as_ref().and_then(|row| mean(row, &played)),
                        strategy,
                        hand_ev: hand_ev.unwrap_or_default(),
                    }
                })
                .collect(),
        };
        let categories: Vec<(u8, u8)> = match board.len() {
            0 => Vec::new(),
            _ => (0..NUM_COMBOS)
                .map(|c| {
                    if COMBO_MASKS[c] & cards_mask(board) != 0 {
                        return (IMPOSSIBLE, IMPOSSIBLE);
                    }
                    let (made, draw) = categorize(board, c);
                    (made as u8, draw as u8)
                })
                .collect(),
        };
        let held = |p: usize| ranges[p].iter().map(|&w| w as f64).sum::<f64>();
        Ok(View {
            node,
            kind: match at.kind {
                NodeKind::Decision => Kind::Decision,
                NodeKind::FoldOut => Kind::Folded,
                NodeKind::Showdown => Kind::Showdown,
            },
            street: at.street,
            board: board.iter().map(|c| c.to_string()).collect(),
            pot: bb(state.pot()),
            player,
            to_call: if decision { bb(state.to_call()) } else { 0.0 },
            probability: (0..players)
                .map(|p| numbers.reach[p].iter().map(|&r| r as f64).sum::<f64>() / held(p).max(f64::MIN_POSITIVE))
                .product::<f64>()
                .min(1.0),
            seats,
            choices,
            history: self.history_of(node),
            ahead: self.ahead_of(node, &state),
            unit: self.payoffs.unit(),
            ev_error: numbers.error,
            made: categories.iter().map(|c| c.0).collect(),
            draws: categories.iter().map(|c| c.1).collect(),
        })
    }

    /// Weight of every hand in a player's range at the start, without those the first board
    /// rules out.
    fn starting_reach(&self, player: usize) -> PerCombo {
        let dead = cards_mask(&self.starting_board());
        let range = match &self.config.spot {
            Some(spot) => Range::parse(&spot.ranges[player]).expect("checked before"),
            None => Range::full(),
        };
        (0..NUM_COMBOS).map(|c| if COMBO_MASKS[c] & dead == 0 { range.weights[c] } else { 0.0 }).collect()
    }

    /// How many hands a player starts with.
    pub(crate) fn starting_combos(&self, player: usize) -> f64 {
        self.starting_reach(player).iter().map(|&w| w as f64).sum::<f64>().max(f64::MIN_POSITIVE)
    }

    /// Without an effort only the reach and the strategy.
    fn numbers(&self, node: usize, board: &[Card], active: &[usize], effort: Option<Effort>) -> Result<Numbers, String> {
        let at = &self.tree.nodes[node];
        let decision = at.kind == NodeKind::Decision;
        let players = self.tree.rules.num_players;
        let clear = |row: &mut PerCombo| {
            let dead = cards_mask(board);
            (0..NUM_COMBOS).filter(|&c| COMBO_MASKS[c] & dead != 0).for_each(|c| row[c] = 0.0);
        };
        let mut numbers = dispatch!(&self.solver, e => {
            let runout = &board[self.starting_board().len()..];
            if decision {
                let v = if effort.is_some() { e.view(node, runout)? } else { e.strategy_view(node, runout)? };
                Numbers {
                    reach: v.reach.to_vec(),
                    strategy: v.strategy,
                    action_ev: v.action_ev,
                    ev: v.ev.to_vec(),
                    equity: v.equity.to_vec(),
                    error: None,
                }
            } else {
                // Take the decision that ended the hand one step further.
                let parent = at.parent as usize;
                let taken = node - self.tree.nodes[parent].first_child as usize;
                let v = e.strategy_view(parent, runout)?;
                let mut reach = v.reach.to_vec();
                reach[v.player].iter_mut().zip(&v.strategy[taken]).for_each(|(r, s)| *r *= s);
                Numbers { reach, strategy: vec![], action_ev: vec![], ev: vec![], equity: vec![], error: None }
            }
        }, s => {
            let reach: Vec<PerCombo> = s.reach(node, board).into_iter().map(|r| r.to_vec()).collect();
            let mut n = Numbers { reach, strategy: vec![], action_ev: vec![], ev: vec![Vec::new(); players], equity: vec![], error: None };
            if decision {
                let actions = at.num_actions as usize;
                let combos: Vec<u16> = (0..NUM_COMBOS as u16).collect();
                let mut rows = vec![0.0; actions * NUM_COMBOS];
                s.strategy(node, board, &combos, &mut rows);
                n.strategy = rows.chunks_exact(NUM_COMBOS).map(|r| r.to_vec()).collect();
                if let Some(effort) = effort.filter(|e| !e.time.is_zero()) {
                    self.sample_values(s, node, board, active, effort, &mut n);
                }
            }
            n
        });
        numbers.reach.iter_mut().for_each(clear);
        let possible = active.iter().all(|&p| numbers.reach[p].iter().any(|&r| r > 0.0));
        if effort.is_some() && numbers.equity.is_empty() && active.len() > 1 && possible {
            let ranges: Vec<&[f32; NUM_COMBOS]> = active.iter().map(|&p| numbers.reach[p][..].try_into().unwrap()).collect();
            let samples = if ranges.len() == 2 { 3_000 } else { 20_000 };
            let mut shares = hand_equities(&ranges, board, samples, 1).into_iter();
            numbers.equity = (0..players).map(|p| if active.contains(&p) { shares.next().unwrap() } else { Vec::new() }).collect();
        }
        Ok(numbers)
    }

    /// Estimates hand values with the sampling engine. If the situation practically never
    /// arises there is nothing to sample, and the values stay unknown.
    fn sample_values(
        &self,
        s: &crate::sampled::Solver,
        node: usize,
        board: &[Card],
        active: &[usize],
        effort: Effort,
        n: &mut Numbers,
    ) {
        let hero = self.tree.nodes[node].player as usize;
        for &p in active {
            // The player to act gets half the time.
            let share = if p == hero { effort.time / 2 } else { effort.time / 2 / (active.len() - 1).max(1) as u32 };
            let start = Instant::now();
            let enough = || start.elapsed() > share || (effort.stop)();
            let Ok(mut values) = s.values(node, board, p, u64::MAX, &enough) else { return };
            for (mean, error) in values.mean.iter_mut().zip(&values.error) {
                mean.iter_mut().zip(error).filter(|(_, e)| e.is_infinite()).for_each(|(m, _)| *m = f32::NAN);
            }
            if p != hero {
                n.ev[p] = values.mean.into_iter().next().unwrap();
                continue;
            }
            n.ev[p] = (0..NUM_COMBOS).map(|c| values.mean.iter().zip(&n.strategy).map(|(v, s)| v[c] * s[c]).sum()).collect();
            let weights = likelihood(p, 0..n.reach.len(), &n.reach);
            let errors = values.error.iter().filter_map(|row| {
                let finite: PerCombo = row.iter().map(|e| if e.is_finite() { *e } else { 0.0 }).collect();
                mean(&finite, &weights)
            });
            n.error = Some(errors.fold(0.0, f64::max));
            n.action_ev = values.mean;
        }
    }

    /// The options at a decision; `state` is the situation there.
    fn offers(&self, node: usize, state: &State) -> Vec<Offer> {
        let rules = &self.tree.rules;
        let owed = state.to_call();
        self.tree.nodes[node]
            .children()
            .map(|child| {
                let action = self.tree.actions[child];
                let (kind, to) = match action {
                    Action::Fold => ("fold", None),
                    Action::Check => ("check", None),
                    Action::Call => ("call", None),
                    Action::Bet(to) => ("bet", Some(to)),
                    Action::Raise(to) => ("raise", Some(to)),
                    Action::AllIn(to) => ("allin", Some(to)),
                };
                let before = state.bet[state.to_act];
                let raised = to.map(|to| to - before - owed);
                Offer {
                    node: child,
                    cards: self.cards_at(child),
                    kind,
                    label: rules.describe(state, action),
                    amount: match (kind, to) {
                        ("call", _) => bb(owed),
                        (_, Some(to)) => bb(to - before),
                        _ => 0.0,
                    },
                    share: raised.map(|r| r as f64 / (state.pot() + owed) as f64),
                }
            })
            .collect()
    }

    fn history_of(&self, node: usize) -> Vec<Step> {
        let mut state = self.tree.rules.start().0;
        let mut steps = Vec::new();
        for pair in self.tree.path(node).windows(2) {
            let (from, to) = (pair[0], pair[1]);
            steps.push(Step {
                node: from,
                player: state.to_act,
                street: self.tree.nodes[from].street,
                pot: bb(state.pot()),
                stack: bb(state.stack[state.to_act]),
                options: self.offers(from, &state),
                chosen: to - self.tree.nodes[from].first_child as usize,
            });
            state = self.tree.rules.apply(&state, self.tree.actions[to]).0;
        }
        steps
    }

    /// Follows the first option, which is to check or to fold, to the end of the street.
    fn ahead_of(&self, node: usize, state: &State) -> Vec<Step> {
        let nodes = &self.tree.nodes;
        let (mut at, mut state) = (node, state.clone());
        let mut steps = Vec::new();
        while nodes[at].kind == NodeKind::Decision {
            at = nodes[at].first_child as usize;
            state = self.tree.rules.apply(&state, self.tree.actions[at]).0;
            if nodes[at].kind != NodeKind::Decision || nodes[at].street != nodes[node].street {
                break;
            }
            steps.push(Step {
                node: at,
                player: state.to_act,
                street: nodes[at].street,
                pot: bb(state.pot()),
                stack: bb(state.stack[state.to_act]),
                options: self.offers(at, &state),
                chosen: 0,
            });
        }
        steps
    }

    /// Strategy at a decision for every card that may have come last. `board` holds the cards
    /// before it.
    pub fn runouts(&self, node: usize, board: &[Card]) -> Result<Vec<Runout>, String> {
        let needed = self.cards_at(node);
        if self.tree.nodes[node].kind != NodeKind::Decision || needed <= self.starting_board().len().max(3) {
            return Err("there is no next card to compare at this node".into());
        }
        let board = board.get(..needed - 1).ok_or("not enough cards on the board")?;
        let cards: Vec<Card> = (0..52).map(Card).filter(|c| c.mask() & cards_mask(board) == 0).collect();
        let look = |card: &Card| -> Result<Runout, String> {
            let view = self.view(node, &[board, &[*card]].concat(), Duration::ZERO)?;
            Ok(Self::summary(&view, vec![card.to_string()], 1))
        };
        match &self.solver {
            // The exact engine does one thing at a time but uses all cores for it.
            Solver::Exact16(_) | Solver::Exact32(_) => cards.iter().map(look).collect(),
            Solver::Sampling(_) => cards.par_iter().map(look).collect(),
        }
    }

    /// Strategy at a decision on the flop for all 1,755 different flops.
    pub fn flops(&self, node: usize) -> Result<Vec<Runout>, String> {
        let at = &self.tree.nodes[node];
        if !self.starts_preflop() || at.street != 1 || at.kind != NodeKind::Decision {
            return Err("flops can be compared at decisions on the flop of a solve that starts preflop".into());
        }
        let index = crate::abstraction::boards(1);
        (0..index.len())
            .into_par_iter()
            .map(|i| {
                let flop = index.board(i);
                let numbers = self.numbers(node, flop, &[], None)?;
                let weights = likelihood(at.player as usize, 0..numbers.reach.len(), &numbers.reach);
                Ok(Runout {
                    cards: flop.iter().rev().map(|c| c.to_string()).collect(),
                    weight: index.weight(i),
                    frequencies: numbers.strategy.iter().map(|row| mean(row, &weights).unwrap_or(0.0)).collect(),
                    ev: None,
                    equity: None,
                })
            })
            .collect()
    }

    fn summary(view: &View, cards: Vec<String>, weight: u32) -> Runout {
        let seat = view.player.map(|p| &view.seats[p]);
        Runout {
            cards,
            weight,
            frequencies: view.choices.iter().map(|c| c.frequency).collect(),
            ev: seat.and_then(|s| s.ev),
            equity: seat.and_then(|s| s.equity),
        }
    }

    /// The situation at a node as a spot of its own, to be solved again with other bet sizes or
    /// by the exact engine. Amounts are in big blinds. Where a solve ends before the flop, `board`
    /// is the one to go on with.
    pub fn spot_at(&self, node: usize, board: &[Card]) -> Result<Config, String> {
        let at = self.tree.nodes.get(node).ok_or("there is no such node")?;
        let ended = at.kind == NodeKind::Showdown && at.street == PREFLOP && self.config.preflop.only;
        if !ended && (at.kind != NodeKind::Decision || at.street == PREFLOP) {
            return Err("only decisions from the flop on can be made into a spot".into());
        }
        let known = self.board_at(node, board)?;
        let (first, board) = if ended {
            if !(3..=5).contains(&board.len()) {
                return Err("this solve ends before the flop; give the 3 to 5 cards of the board to go on with".into());
            }
            (node, board)
        } else {
            // Go back to the first decision of the street, so that all bets of it are left to solve.
            let path = self.tree.path(node);
            (*path.iter().find(|&&n| self.tree.nodes[n].street == at.street).unwrap(), known)
        };
        let state = self.tree.state_at(first);
        if ended && state.players(state.active()).any(|p| state.stack[p] == 0) {
            return Err("somebody is all-in here, so there is nothing left to decide".into());
        }
        let numbers = self.numbers(first, board, &[], None)?;
        // Players act in the order in which they do after the flop.
        let mut order: Vec<usize> = Vec::new();
        let n = self.tree.rules.num_players;
        let seats: Vec<usize> = match &self.config.game {
            Some(_) if n == 2 => vec![1, 0],
            Some(_) => (0..n).map(|i| (n - 2 + i) % n).collect(),
            None => (0..n).collect(),
        };
        order.extend(seats.into_iter().filter(|&p| state.active() >> p & 1 == 1));

        let scale = self.config.big_blind();
        let mut config = self.config.clone();
        config.game = None;
        config.preflop = Default::default();
        config.abstraction = Default::default();
        if let Some(rake) = &mut config.rake {
            rake.cap = if rake.cap < f64::MAX { rake.cap / scale } else { rake.cap };
        }
        if let Some(icm) = &mut config.icm {
            icm.others.iter_mut().for_each(|s| *s /= scale);
            icm.field.iter_mut().for_each(|(_, s)| *s /= scale);
            // Whoever has folded is still in the tournament.
            icm.others.extend((0..n).filter(|p| !order.contains(p) && state.stack[*p] > 0).map(|p| bb(state.stack[p])));
            if !icm.bounties.is_empty() {
                icm.bounties = order.iter().map(|&p| icm.bounties[p]).collect();
            }
        }
        let ranges = order.iter().map(|&p| {
            // The most frequent hand gets the full weight.
            let top = numbers.reach[p].iter().copied().fold(0.0, f32::max);
            if top == 0.0 {
                return Err(format!("{} never plays like this, so there is no range to solve with", self.tree.rules.names[p]));
            }
            let mut range = Range::empty();
            range.weights.iter_mut().zip(&numbers.reach[p]).for_each(|(w, &r)| *w = r / top);
            self.keep_held(p, &mut range.weights);
            Ok(range.to_string())
        });
        config.spot = Some(SpotConfig {
            board: cards_to_string(board),
            pot: bb(state.pot()),
            stacks: order.iter().map(|&p| bb(state.stack[p])).collect(),
            ranges: ranges.collect::<Result<_, _>>()?,
            names: order.iter().map(|&p| self.tree.rules.names[p].clone()).collect(),
            big_blind: 1.0,
        });
        config.validate()?;
        Ok(config)
    }

    /// Finds the node after a line like `r2.5 f c / x b50% c / x`. Amounts are total bets in big
    /// blinds or, with a percent sign, shares of the pot; the closest one offered is taken.
    pub fn follow(&self, line: &str) -> Result<usize, String> {
        let mut node = 0;
        let mut state = self.tree.rules.start().0;
        for word in line.split([' ', ',', '/']).filter(|w| !w.is_empty()) {
            let offers = self.offers(node, &state);
            if offers.is_empty() {
                return Err(format!("the hand is over before '{word}'"));
            }
            let who = &self.tree.rules.names[state.to_act];
            let complain = || {
                let list: Vec<&str> = offers.iter().map(|o| o.label.as_str()).collect();
                format!("'{word}' does not fit; {who} can {}", list.join(", "))
            };
            let lower = word.to_ascii_lowercase();
            let digits = lower.trim_start_matches(|c: char| c.is_ascii_alphabetic() || c == '-');
            let name = &lower[..lower.len() - digits.len()];
            let kinds: &[&str] = match name {
                "f" | "fold" => &["fold"],
                "x" | "k" | "check" => &["check"],
                "c" | "call" => &["call", "check"],
                "a" | "ai" | "allin" | "all-in" | "shove" => &["allin"],
                "b" | "bet" | "r" | "raise" => &["bet", "raise", "allin"],
                _ => return Err(complain()),
            };
            let mut candidates: Vec<&Offer> = offers.iter().filter(|o| kinds.contains(&o.kind)).collect();
            if kinds == ["allin"] && candidates.is_empty() {
                // Calling can take the whole stack as well.
                candidates.extend(offers.iter().filter(|o| o.amount == bb(state.stack[state.to_act])));
            }
            let wanted = match digits.trim_end_matches("bb") {
                "" => None,
                text => Some(match text.strip_suffix('%') {
                    Some(p) => (p.parse::<f64>().map_err(|_| complain())? / 100.0, true),
                    None => (text.parse::<f64>().map_err(|_| complain())?, false),
                }),
            };
            let chosen = match wanted {
                None if candidates.len() == 1 || name != "b" && name != "bet" && name != "r" && name != "raise" => candidates.first(),
                None => None,
                Some((size, percent)) => {
                    let bet = bb(state.bet[state.to_act]);
                    let value = |o: &Offer| if percent { o.share.unwrap_or(f64::MAX) } else { o.amount + bet };
                    let off = |o: &Offer| (value(o) / size).ln().abs();
                    candidates.iter().filter(|o| off(o) < 0.12).min_by(|a, b| off(a).total_cmp(&off(b)))
                }
            };
            let next = chosen.ok_or_else(complain)?.node;
            state = self.tree.rules.apply(&state, self.tree.actions[next]).0;
            node = next;
        }
        Ok(node)
    }

    /// Who plays, and for what, in one line.
    pub fn title(config: &Config) -> String {
        let list = |stacks: &[f64], big_blind: f64| {
            let all: Vec<String> = stacks.iter().map(|s| format_bb((s / big_blind * UNITS_PER_BB).round() as i32)).collect();
            if all.iter().all(|s| *s == all[0]) { format!("{}bb", all[0]) } else { format!("{} bb", all.join("/")) }
        };
        let extra = match (&config.icm, &config.rake) {
            (Some(icm), _) if icm.bounties.iter().any(|&b| b > 0.0) => ", ICM with bounties",
            (Some(_), _) => ", ICM",
            (_, Some(r)) if r.percent > 0.0 => ", raked",
            _ => "",
        };
        let only = if config.preflop.only { ", preflop only" } else { "" };
        match (&config.game, &config.spot) {
            (Some(g), _) if g.stacks.len() == 2 => format!("Heads-up, {}{only}{extra}", list(&g.stacks, g.blinds[1])),
            (Some(g), _) => {
                let names = crate::config::position_names(g.stacks.len());
                let taken = g.stacks.iter().zip(names).filter(|(_, n)| !g.empty.iter().any(|e| e == n));
                let stacks: Vec<f64> = taken.map(|(s, _)| *s).collect();
                format!("{} players, {}{only}{extra}", stacks.len(), list(&stacks, g.blinds[1]))
            }
            (_, Some(s)) => {
                let players = if s.names.is_empty() { format!("{} players", s.stacks.len()) } else { s.names.join(" vs ") };
                let pot = format_bb((s.pot / s.big_blind * UNITS_PER_BB).round() as i32);
                format!("{} · {players}, pot {pot}bb, {}{extra}", s.board, list(&s.stacks, s.big_blind))
            }
            _ => String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TURN: &str = "[spot]\nboard = \"Ks9s4d3h\"\npot = 6\nstacks = [20, 20]\nnames = [\"BB\", \"BTN\"]\n\
        ranges = [\"99-66,AJs-A9s,KTs+,QTs+,T9s\", \"99+,ATs+,KTs+,QJs,T8s+\"]\n\
        [postflop]\nbet = [\"33%\", \"75%\"]\nraise = [\"60%\"]\nmax_raises = 1\n";

    fn solved(toml: &str, steps: u64) -> Solution {
        let mut s = Solution::new(&Config::from_toml(toml).unwrap(), &|_| {}).unwrap();
        s.limits.steps = steps;
        s.limits.target = 0.0;
        s.advance(Duration::from_secs(600), &|| false);
        s
    }

    fn look(s: &Solution, line: &str, board: &str) -> View {
        s.view(s.follow(line).unwrap(), &parse_cards(board).unwrap(), Duration::from_millis(300)).unwrap()
    }

    #[test]
    fn lines_are_followed() {
        let s = solved(TURN, 1);
        let labels = |line: &str| -> Vec<String> {
            let node = s.follow(line).unwrap();
            s.offers(node, &s.tree.state_at(node)).into_iter().map(|o| o.label).collect()
        };
        assert_eq!(s.follow("").unwrap(), 0);
        for same in ["x b33% r c / x", "check bet1.98 raise call check", "k,b2bb,r,c/k", "X B33% R60% C X"] {
            assert_eq!(s.follow(same).unwrap(), s.follow("x b2 r c x").unwrap(), "{same}");
        }
        assert_ne!(s.follow("b33%").unwrap(), s.follow("b75%").unwrap());
        assert!(labels("x b75%").iter().any(|l| l.starts_with("fold")));
        for bad in ["c", "b", "b200%", "q", "x x x x x", "b33% f x", "b1.2.3"] {
            assert!(bad == "c" || s.follow(bad).is_err(), "{bad}");
        }
        assert!(s.follow("b200%").unwrap_err().contains("BB can"));
    }

    /// Numbers of a view that have to fit each other whatever the strategies are.
    #[track_caller]
    fn check_sums(v: &View, tolerance: f64) {
        assert!((v.seats.iter().filter(|s| !s.folded).map(|s| s.equity.unwrap()).sum::<f64>() - 1.0).abs() < 1e-3);
        let Some(hero) = v.player else { return };
        assert!((v.choices.iter().map(|c| c.frequency).sum::<f64>() - 1.0).abs() < 1e-3);
        // Together the players win the pot, and a player's value is the mean over the choices.
        let total: f64 = v.seats.iter().map(|s| s.ev.unwrap_or(0.0)).sum();
        assert!((total - v.pot).abs() < tolerance * v.pot, "{total} of {}", v.pot);
        let mean: f64 = v.choices.iter().map(|c| c.frequency * c.ev.unwrap_or(0.0)).sum();
        assert!((mean - v.seats[hero].ev.unwrap()).abs() < tolerance * v.pot);
        for c in v.choices.iter().filter(|c| c.option.kind == "fold") {
            assert!(c.hand_ev.iter().all(|&x| x.abs() < 1e-4), "folding is worth nothing");
        }
    }

    #[test]
    fn exact_views_add_up() {
        let s = solved(TURN, 40);
        for (line, board, pot, bets) in [
            ("", "Ks9s4d3h", 6.0, [0.0, 0.0]),
            ("x b75%", "Ks9s4d3h", 10.5, [0.0, 4.5]),
            ("b33% r", "Ks9s4d3h", 15.936, [1.98, 7.956]),
            ("x b75% c", "Ks9s4d3h2c", 15.0, [0.0, 0.0]),
            ("x x b33%", "Ks9s4d3hQs", 7.98, [1.98, 0.0]),
        ] {
            let v = look(&s, line, board);
            check_sums(&v, 1e-3);
            assert_eq!(v.board.concat(), board);
            assert!((v.pot - pot).abs() < 1e-9 && v.history.len() == line.split_whitespace().count(), "{line}: {}", v.pot);
            assert_eq!([0, 1].map(|p| v.seats[p].bet), bets, "{line}");
            assert!(v.seats.iter().all(|s| (s.invested + s.stack - 20.0).abs() < 1e-9));
            assert!(v.probability > 0.0 && v.probability <= 1.0);
        }
        // Boards that do not fit are refused.
        let node = s.follow("x x").unwrap();
        for bad in ["Ks9s4d3h", "Ks9s4d2h2c", "Ks9s4d3h3h", "Ks9s"] {
            assert!(s.view(node, &parse_cards(bad).unwrap_or_default(), Duration::ZERO).is_err(), "{bad}");
        }
        assert!(s.view(1 << 40, &[], Duration::ZERO).is_err());
        // The end of a hand can be looked at too.
        let v = look(&s, "b75% f", "Ks9s4d3h");
        assert!(v.kind == Kind::Folded && v.seats[1].folded && v.choices.is_empty() && v.player.is_none());
        let v = look(&s, "x x x x", "Ks9s4d3h2c");
        assert!(v.kind == Kind::Showdown && !v.seats[1].folded);
        check_sums(&v, 0.0);
    }

    #[test]
    fn strategies_alone_are_the_same() {
        let sampled = format!("{TURN}[solve]\nengine = \"sampling\"\n[abstraction]\nriver = 0\n");
        for s in [solved(TURN, 10), solved(&sampled, 5_000)] {
            for (line, board) in [("x b75%", "Ks9s4d3h"), ("x x", "Ks9s4d3h2c"), ("b75% f", "Ks9s4d3h")] {
                let (node, board) = (s.follow(line).unwrap(), parse_cards(board).unwrap());
                let (whole, brief) = (s.view(node, &board, Duration::ZERO).unwrap(), s.strategy(node, &board).unwrap());
                assert!((0..2).all(|p| whole.seats[p].reach == brief.seats[p].reach), "{line}");
                assert!(whole.choices.iter().zip(&brief.choices).all(|(a, b)| a.strategy == b.strategy && a.frequency == b.frequency));
                assert!(brief.seats.iter().all(|s| s.ev.is_none() && s.equity.is_none() && s.hand_ev.is_empty()));
            }
        }
    }

    #[test]
    fn sampled_views_add_up() {
        let s = solved(&format!("{TURN}[solve]\nengine = \"sampling\"\n[abstraction]\nriver = 0\n"), 60_000);
        for (line, board) in [("", "Ks9s4d3h"), ("x b75%", "Ks9s4d3h"), ("x x", "Ks9s4d3h2c")] {
            let v = look(&s, line, board);
            assert!(v.ev_error.unwrap() > 0.0);
            check_sums(&v, 0.05);
        }
        assert!(s.view(0, &s.starting_board(), Duration::ZERO).unwrap().seats[0].ev.is_none());
    }

    #[test]
    fn equities_add_up_after_somebody_has_folded() {
        let ranges = "[\"AA,AKs,99\", \"AA,AKo,QJs\", \"AJs,ATs,KQs,99\"]";
        let spot = format!("[spot]\nboard = \"Ks9s4d3h\"\npot = 6\nstacks = [20, 20, 20]\nranges = {ranges}\n");
        let s = solved(&format!("{spot}[postflop]\nbet = [\"75%\"]\nmax_raises = 0\n[solve]\nthreads = 2\n"), 2_000);
        let v = look(&s, "b75% f", "Ks9s4d3h");
        assert!(v.seats[1].folded && v.player == Some(2));
        let equities = [0, 2].map(|p| v.seats[p].equity.unwrap());
        assert!((equities[0] + equities[1] - 1.0).abs() < 1e-3, "{equities:?}");
    }

    #[test]
    fn nothing_is_made_up_where_nobody_else_has_a_hand() {
        // With two aces the BTN leaves the BB none of its own, whatever happens before.
        let spot = "[spot]\nboard = \"Ks9s4d3h\"\npot = 6\nstacks = [20, 20]\nnames = [\"BB\", \"BTN\"]\n\
            ranges = [\"AhQh,AcQh,AhJh:0.3,AcJh:0.7\", \"AhAc,QQ,88\"]\n[postflop]\nbet = [\"75%\"]\nraise = []\n";
        for engine in ["exact", "sampling"] {
            let s = solved(&format!("{spot}[solve]\nengine = \"{engine}\"\nthreads = 2\n"), if engine == "exact" { 30 } else { 20_000 });
            let v = look(&s, "x", "Ks9s4d3h");
            let [aces, queens] = ["AhAc", "QdQc"].map(|h| {
                let cards = parse_cards(h).unwrap();
                combo_index(cards[0], cards[1])
            });
            let btn = &v.seats[1];
            assert!(btn.reach[aces] == 1.0 && btn.hand_equity[aces].is_nan() && btn.hand_ev[aces].is_nan(), "{engine}");
            assert!(v.choices.iter().all(|c| c.hand_ev[aces].is_nan() && c.hand_ev[queens].is_finite()), "{engine}");
            assert!((0.6..1.0).contains(&btn.hand_equity[queens]) && btn.ev.unwrap() > 0.0, "{engine}");
            // The rest still adds up.
            check_sums(&v, if engine == "exact" { 1e-3 } else { 0.05 });
        }
    }

    #[test]
    fn solves_can_end_before_the_flop() {
        let s = solved("[game]\nstacks = [100, 100]\n[preflop]\nonly = true\n[solve]\nthreads = 2\n", 20_000);
        assert_eq!(s.tree.stats().decisions[1..], [0, 0, 0]);
        assert!(Solution::title(&s.config).ends_with("preflop only"));
        let v = look(&s, "r2.5 c", "");
        assert!(v.kind == Kind::Showdown && v.street == 0 && v.board.is_empty());
        assert_eq!((v.pot, v.seats[0].stack), (5.0, 97.5));
        check_sums(&v, 0.0);
        check_sums(&look(&s, "", ""), 0.05);

        // It goes on from any flop, with the ranges that got there.
        let spot_at = |line: &str, board: &str| s.spot_at(s.follow(line).unwrap(), &parse_cards(board).unwrap());
        let config = spot_at("r2.5 c", "Ks7h2d").unwrap();
        let spot = config.spot.as_ref().unwrap();
        assert_eq!((spot.board.replace(' ', "").as_str(), spot.pot, &spot.stacks[..], spot.names.join(" ")), ("Ks7h2d", 5.0, &[97.5; 2][..], "BB SB".into()));
        assert!(!config.preflop.only && config.game.is_none());
        let v = look(&s, "r2.5 c", "");
        let range = Range::parse(&spot.ranges[1]).unwrap();
        let top = v.seats[0].reach.iter().copied().fold(0.0, f32::max);
        for c in 0..NUM_COMBOS {
            let dead = COMBO_MASKS[c] & cards_mask(&parse_cards("Ks7h2d").unwrap()) != 0;
            let expect = if dead { 0.0 } else { v.seats[0].reach[c] / top };
            assert!((range.weights[c] - expect).abs() < 1e-3, "{}: {} {expect}", combo_name(c), range.weights[c]);
        }
        assert!(s.spot_at(s.follow("r2.5 c").unwrap(), &[Card(0), Card(1), Card(0)]).is_err());
        for (line, board) in [("r2.5 c", ""), ("r2.5 c", "Ks7h"), ("r2.5 f", "Ks7h2d"), ("", "Ks7h2d")] {
            assert!(spot_at(line, board).is_err(), "{line} {board}");
        }
        assert!(spot_at("r2.5 r r a c", "Ks7h2d").unwrap_err().contains("all-in"));
    }

    #[test]
    fn players_ahead_are_listed() {
        let s = solved("[game]\nstacks = [10, 10, 10, 10]\n[preflop]\nlimp = \"none\"\nopen = \"allin\"\n[solve]\nthreads = 2\n", 100);
        let ahead = |line: &str| look(&s, line, "").ahead.iter().map(|a| (a.player, a.stack)).collect::<Vec<_>>();
        // The big blind has nothing to decide once everybody has folded.
        assert_eq!(ahead(""), [(1, 10.0), (2, 9.5)]);
        assert_eq!(ahead("a"), [(2, 9.5), (3, 9.0)]);
        assert_eq!(ahead("f f a"), []);
        let v = look(&s, "", "");
        assert_eq!(v.ahead[1].node, s.follow("f f").unwrap());
        assert_eq!(v.ahead[1].options.iter().map(|o| o.kind).collect::<Vec<_>>(), ["fold", "allin"]);

        // Checks lead on as well, but not to the next street.
        let s = solved(TURN, 1);
        assert_eq!(look(&s, "", "Ks9s4d3h").ahead.iter().map(|a| a.node).collect::<Vec<_>>(), [s.follow("x").unwrap()]);
        assert!(look(&s, "x", "Ks9s4d3h").ahead.is_empty() && look(&s, "b75% f", "Ks9s4d3h").ahead.is_empty());
    }

    #[test]
    fn next_cards_are_compared() {
        let s = solved(TURN, 20);
        let node = s.follow("x x").unwrap();
        let cards = s.runouts(node, &s.starting_board()).unwrap();
        assert_eq!(cards.len(), 48);
        for r in cards.iter().step_by(11) {
            let v = look(&s, "x x", &format!("Ks9s4d3h{}", r.cards[0]));
            assert!(r.frequencies.iter().zip(&v.choices).all(|(a, b)| (a - b.frequency).abs() < 1e-6));
            assert!((r.ev.unwrap() - v.seats[0].ev.unwrap()).abs() < 1e-6);
        }
        assert!(s.runouts(0, &s.starting_board()).is_err() && s.flops(node).is_err());
    }

    /// A later decision solved on its own must be worth about the same as within the whole.
    #[test]
    fn positions_can_be_solved_again() {
        let s = solved(TURN, 300);
        let board = "Ks9s4d3h2c";
        let node = s.follow("x b75% c / x").unwrap();
        let config = s.spot_at(node, &parse_cards(board).unwrap()).unwrap();
        let spot = config.spot.as_ref().unwrap();
        assert_eq!((spot.board.replace(' ', "").as_str(), spot.pot, &spot.stacks[..], &spot.names[..]), (board, 15.0, &[15.5; 2][..], &["BB".to_string(), "BTN".into()][..]));
        // What is written to a file is what was meant.
        let again = solved(&config.to_toml(), 300);
        let (a, b) = (look(&s, "x b75% c", board), look(&again, "", board));
        for p in 0..2 {
            let (a, b) = (&a.seats[p], &b.seats[p]);
            assert!((a.ev.unwrap() - b.ev.unwrap()).abs() < 0.02 * 15.0, "{:?} {:?}", a.ev, b.ev);
            assert!((a.equity.unwrap() - b.equity.unwrap()).abs() < 1e-3);
        }
        assert!(s.spot_at(s.follow("x f").unwrap_or(1 << 40), &[]).is_err());
    }

    #[test]
    fn numbers_are_shortened() {
        #[derive(Serialize)]
        struct Row(#[serde(serialize_with = "digits")] PerCombo);
        let text = serde_json::to_string(&Row(vec![0.0, 1.0 / 3.0, 12.345678, -0.000123456, f32::NAN])).unwrap();
        assert_eq!(text, "[0.0,0.33333,12.346,-0.00012346,null]");
    }
}
