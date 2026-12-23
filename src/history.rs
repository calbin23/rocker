//! Hands that were played: what the files of poker rooms tell about them, and how the solver sees
//! them.

use crate::betting::{FLOP, Outcome, PREFLOP, RIVER, Rules, State, format_bb};
use crate::config::*;
use crate::tree::Tree;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Act {
    Ante,
    #[serde(rename = "sb")]
    SmallBlind,
    #[serde(rename = "bb")]
    BigBlind,
    Fold,
    Check,
    Call,
    Bet,
    Raise,
}

impl Act {
    /// Whether nobody was asked.
    pub fn is_forced(self) -> bool {
        matches!(self, Act::Ante | Act::SmallBlind | Act::BigBlind)
    }
}

/// Something that a player does. Amounts are in chips, or in money at a cash table.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Action {
    pub street: u8,
    /// Position in [`Hand::players`].
    pub player: usize,
    pub act: Act,
    /// What it adds to the pot, and the total bet on the street after it.
    pub chips: f64,
    pub to: f64,
    pub all_in: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Player {
    pub seat: u8,
    pub name: String,
    /// Before antes and blinds.
    pub stack: f64,
    pub bounty: Option<String>,
    /// The two cards, if they were seen, and what they made at the showdown.
    pub cards: Option<String>,
    pub shown: Option<String>,
    /// Taken out of the pot in the end.
    pub won: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Hand {
    pub id: String,
    /// When it began, in seconds since 1970.
    pub time: u64,
    pub level: Option<u32>,
    pub table: String,
    /// Seats at the table, taken or not, and the one with the button.
    pub seats: u8,
    pub button: u8,
    pub blinds: [f64; 2],
    pub ante: f64,
    /// Everybody at the table, by seat.
    pub players: Vec<Player>,
    /// Whose cards were dealt open.
    pub hero: Option<usize>,
    pub actions: Vec<Action>,
    /// All cards that came, such as `Ks7h2d`.
    pub board: String,
    pub pot: f64,
    pub rake: f64,
}

/// Who plays, in the order of acting before the flop.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Table {
    /// Players by position. The seat of the small blind can be empty.
    pub seats: Vec<Option<usize>>,
    pub names: Vec<&'static str>,
}

/// The most important things about a hand, for a list.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Summary {
    pub id: String,
    pub time: u64,
    /// Players who were dealt in.
    pub players: usize,
    /// Of the player whose cards are known; the rest is about that player, too.
    pub position: Option<&'static str>,
    pub cards: Option<String>,
    /// In big blinds: at the start, and how much was won or lost.
    pub stack: f64,
    pub net: f64,
    /// Put chips in without having to.
    pub played: bool,
    /// The last street on which the player was still in, and whether the cards were shown.
    pub street: u8,
    pub showdown: bool,
    /// Number of decisions.
    pub decisions: usize,
}

/// How to judge a hand.
#[derive(Clone, Debug)]
pub struct Plan {
    /// The whole hand, for the decisions before the flop and the ranges after it.
    pub whole: Config,
    /// Settings for every later street with something to decide, on the cards that came.
    pub later: Vec<Config>,
}

/// Largest betting trees for a hand and for a street of it.
const NODES: u64 = 200_000;
const STREET_NODES: u64 = 60_000;
/// Trees up to this size get good in the time that is given. Larger ones get more, up to so many
/// times as much. With eight players and five on the flop, what a call before the flop was worth
/// varied by 4% of the pot otherwise, and by 2% like this.
const EASY: u64 = 60_000;
const MOST_TIME: f64 = 3.0;
const EASY_STREET: u64 = 30_000;
const MOST_STREET_TIME: f64 = 2.0;
/// Beyond this it is not worth trying.
const TOO_MANY_NODES: u64 = 2_500_000;

impl Hand {
    pub fn bb(&self) -> f64 {
        self.blinds[1]
    }

    /// Finds out who plays where. Some at the table can be left out of a hand, for example
    /// because they have just sat down.
    pub fn table(&self) -> Result<Table, String> {
        let dealt = |p: &usize| self.actions.iter().any(|a| a.player == *p);
        let poster = |act: Act| self.actions.iter().find(|a| a.act == act).map(|a| a.player);
        let last = poster(Act::BigBlind).ok_or("nobody posted the big blind")?;
        let mut order: Vec<usize> = (0..self.players.len()).filter(dealt).collect();
        order.sort_by_key(|&p| self.players[p].seat);
        let at = order.iter().position(|&p| p == last).expect("posted");
        order.rotate_left(at + 1);
        if order.len() < 2 {
            return Err("there was nobody to play against".into());
        }
        let mut seats: Vec<Option<usize>> = order.into_iter().map(Some).collect();
        match poster(Act::SmallBlind) {
            Some(p) if seats[seats.len() - 2] == Some(p) => {}
            Some(_) => return Err("the blinds do not sit next to each other".into()),
            None => seats.insert(seats.len() - 1, None),
        }
        if seats.len() > crate::betting::MAX_PLAYERS {
            return Err("there are too many players".into());
        }
        Ok(Table { names: position_names(seats.len()), seats })
    }

    /// What the players decided, in order.
    fn decisions(&self) -> Vec<&Action> {
        self.actions.iter().filter(|a| !a.act.is_forced()).collect()
    }

    pub fn summary(&self) -> Summary {
        let table = self.table().ok();
        let own = |p: usize| self.actions.iter().filter(move |a| a.player == p);
        let bb = self.bb();
        let hero = self.hero;
        let street = match self.board.len() / 2 {
            0 => 0,
            cards => cards as u8 - 2,
        };
        let folded = hero.and_then(|h| own(h).find(|a| a.act == Act::Fold)).map(|a| a.street);
        Summary {
            id: self.id.clone(),
            time: self.time,
            players: table.as_ref().map_or(0, |t| t.seats.iter().flatten().count()),
            position: table.and_then(|t| Some(t.names[t.seats.iter().position(|s| s.is_some() && *s == hero)?])),
            cards: hero.and_then(|h| self.players[h].cards.clone()),
            stack: hero.map_or(0.0, |h| self.players[h].stack / bb),
            net: hero.map_or(0.0, |h| (self.players[h].won - own(h).map(|a| a.chips).sum::<f64>()) / bb),
            played: hero.is_some_and(|h| own(h).any(|a| a.street == PREFLOP && matches!(a.act, Act::Call | Act::Bet | Act::Raise))),
            street: folded.unwrap_or(street),
            showdown: folded.is_none() && hero.is_some_and(|h| self.players[h].shown.is_some()),
            decisions: hero.map_or(0, |h| own(h).filter(|a| !a.act.is_forced()).count()),
        }
    }

    /// Players who fold before anything else happens, up to the one whose cards are known. They
    /// leave nothing behind but their antes, and without them there is much less to solve. After
    /// the flop the small blind acts first only if there are three, so as many always stay.
    pub fn gone(&self) -> usize {
        let Ok(table) = self.table() else { return 0 };
        let folds = |a: &Action| a.act == Act::Fold && Some(a.player) != self.hero;
        let first = table.seats.iter().zip(self.decisions()).take_while(|(seat, a)| **seat == Some(a.player) && folds(a));
        first.count().min(table.seats.len().saturating_sub(3))
    }

    /// How the solver can judge this hand. It spends so many seconds on what happens before the
    /// flop, as many on the flop, and less on the streets after it. Large trees take longer.
    pub fn plan(&self, seconds: f64) -> Result<Plan, String> {
        let hero = self.hero.ok_or("nobody's cards are known")?;
        let cards = self.players[hero].cards.clone().ok_or("nobody's cards are known")?;
        let table = self.table()?;
        let moves = self.decisions();
        let last = moves.iter().rposition(|a| a.player == hero).ok_or("there was nothing to decide")?;

        let gone = self.gone();
        let seats = &table.seats[gone..];
        let names = position_names(seats.len());

        // The antes that are left behind are spread over the others, on top of their stacks.
        let bb = self.bb();
        let round = |x: f64| (x * UNITS_PER_BB).round() / UNITS_PER_BB;
        let ante_of = |p: usize| self.actions.iter().filter(|a| a.player == p && a.act == Act::Ante).map(|a| a.chips).sum::<f64>();
        let antes: f64 = (0..self.players.len()).map(ante_of).sum();
        let ante = round(antes / bb / seats.iter().flatten().count() as f64);
        // Whoever has nothing left after the ante keeps a crumb, because the solver needs a stack.
        let behind = |p: usize| round((self.players[p].stack - ante_of(p)) / bb);
        let broke: Vec<bool> = seats.iter().map(|s| s.is_some_and(|p| behind(p) <= 0.0)).collect();
        let stack = |s: &Option<usize>| s.map_or(1.0, behind).max(1.0 / UNITS_PER_BB) + ante;
        let mut whole = Config {
            game: Some(GameConfig {
                stacks: seats.iter().map(stack).collect(),
                blinds: [round(self.blinds[0] / bb), 1.0],
                ante,
                bb_ante: 0.0,
                empty: seats.iter().zip(&names).filter(|(s, _)| s.is_none()).map(|(_, n)| n.to_string()).collect(),
            }),
            spot: None,
            icm: None,
            rake: None,
            played: None,
            preflop: before_the_flop(seats.len()),
            postflop: coarse(),
            abstraction: Default::default(),
            solve: SolveConfig { engine: Engine::Sampling, time: seconds, checkpoint: 0.0, ..Default::default() },
        };

        // Play it as the solver does, which also makes sure that it understands the hand.
        let rules = Rules::new(&whole)?;
        let (mut state, mut outcome) = rules.start();
        let mut line: Vec<(u8, String)> = Vec::new();
        let mut starts: Vec<State> = Vec::new();
        for a in &moves[gone..=last] {
            loop {
                if outcome != Outcome::Decision {
                    return Err("the hand goes on although nobody can bet any more".into());
                }
                if state.street > starts.last().map_or(PREFLOP, |s| s.street) {
                    starts.push(state.clone());
                }
                if seats[state.to_act] == Some(a.player) && state.street == a.street {
                    break;
                }
                if !broke[state.to_act] {
                    return Err("the players do not act in the usual order".into());
                }
                // The crumb goes in as well.
                let word = if state.to_call() > 0 { "c" } else { "x" };
                line.push((state.street, word.into()));
                (state, outcome) = rules.apply(&state, rules.read(&state, word)?);
            }
            let word = match a.act {
                Act::Fold => "f".into(),
                Act::Check => "x".into(),
                Act::Call => "c".into(),
                _ if a.all_in => "a".into(),
                _ => format!("{}{}", if a.act == Act::Bet { 'b' } else { 'r' }, format_bb((a.to / bb * UNITS_PER_BB).round() as i32)),
            };
            let action = rules.read(&state, &word)?;
            line.push((state.street, word));
            (state, outcome) = rules.apply(&state, action);
        }

        let judged = seats.iter().position(|s| *s == Some(hero)).ok_or("the player was not dealt in")?;
        let played = |on: u8| PlayedConfig {
            line: line.iter().filter(|(street, _)| *street == on).map(|(_, word)| &word[..]).collect::<Vec<_>>().join(" "),
            board: self.board.clone(),
            player: names[judged].into(),
            hand: cards.clone(),
            id: self.id.clone(),
        };
        // As fine as the size of the tree allows. The last of the settings has to do.
        whole.played = Some(played(PREFLOP));
        let settings = [(3, 3, 1, 5), (2, 3, 1, 5), (2, 3, 0, 4), (2, 3, 0, 3), (2, 2, 0, 2)];
        for (i, (flop_players, all_in_players, raises, betting_players)) in settings.into_iter().enumerate() {
            whole.preflop.max_flop_players = flop_players;
            whole.preflop.max_allin_players = all_in_players;
            (whole.postflop.max_raises, whole.postflop.max_players) = (raises, betting_players);
            let most = if i + 1 < settings.len() { NODES } else { TOO_MANY_NODES };
            let nodes = Tree::measure(&Rules::new(&whole)?, most).nodes;
            whole.solve.time = seconds * (nodes as f64 / EASY as f64).clamp(1.0, MOST_TIME);
            if nodes < most {
                break;
            } else if most == TOO_MANY_NODES {
                return Err("there are too many ways to play this hand".into());
            }
        }
        let later = starts.iter().map(|start| self.street(&whole, &rules, start, played(start.street), seconds));
        Ok(Plan { later: later.collect::<Result<_, _>>()?, whole })
    }

    /// Settings for a street after the flop, with everything a spot needs but the ranges.
    fn street(&self, whole: &Config, rules: &Rules, start: &State, played: PlayedConfig, seconds: f64) -> Result<Config, String> {
        let order: Vec<usize> = rules.order(FLOP).filter(|&p| start.active() >> p & 1 == 1).collect();
        let bb = |units: i32| units as f64 / UNITS_PER_BB;
        let mut config = whole.clone();
        config.game = None;
        config.preflop = Default::default();
        config.played = Some(played);
        // The ranges make no difference for the size.
        config.spot = Some(SpotConfig {
            board: self.board.get(..2 * (start.street as usize + 2)).ok_or("some cards of the board are missing")?.into(),
            pot: bb(start.pot()),
            stacks: order.iter().map(|&p| bb(start.stack[p])).collect(),
            ranges: vec!["random".into(); order.len()],
            names: order.iter().map(|&p| rules.names[p].clone()).collect(),
            big_blind: 1.0,
        });
        let mut nodes = 0;
        for postflop in after_the_flop(start.street) {
            config.postflop = postflop;
            nodes = Tree::measure(&Rules::new(&config)?, STREET_NODES).nodes;
            if nodes < STREET_NODES {
                break;
            }
        }
        // With few cards to come there is less to learn, and with two players time to be exact.
        let share = [1.0, 1.0, 0.6, 0.4][start.street as usize];
        config.solve.time = seconds * share * (nodes as f64 / EASY_STREET as f64).clamp(1.0, MOST_STREET_TIME);
        if start.street > FLOP {
            config.solve.engine = Engine::Auto;
        }
        Ok(config)
    }
}

fn sizes(list: &[&str]) -> Sizes {
    Sizes(list.iter().map(|s| Size::parse(s).expect("built-in size")).collect())
}

/// Usual sizes. What was really played comes on top.
fn before_the_flop(seats: usize) -> PreflopConfig {
    let mut c = PreflopConfig {
        limp: Limp::Sb,
        open: sizes(&["2.2x+1x"]),
        threebet: sizes(&["3x+1x"]),
        threebet_oop: Some(sizes(&["3.7x+1x"])),
        fourbet: sizes(&["2.3x"]),
        fivebet: sizes(&["allin"]),
        allin_threshold: 0.45,
        allin_below: 25.0,
        ..Default::default()
    };
    if seats > 2 {
        c.open_by_position.insert("SB".into(), sizes(&["3x+1x"]));
    }
    c
}

/// Enough to tell what hands are worth before the flop.
fn coarse() -> PostflopConfig {
    PostflopConfig {
        bet: sizes(&["50%"]),
        raise: sizes(&["60%"]),
        multiway: StreetSizes { max_raises: Some(0), ..Default::default() },
        ..Default::default()
    }
}

/// Settings for the board that came, the finest first.
fn after_the_flop(street: u8) -> Vec<PostflopConfig> {
    let way = |bets: &[&str], raises: usize, several: &[&str], several_raises: usize, players: usize| PostflopConfig {
        bet: sizes(bets),
        raise: sizes(&["60%"]),
        max_raises: raises,
        max_players: players,
        allin_spr: 2.0,
        multiway: StreetSizes { bet: Some(sizes(several)), max_raises: Some(several_raises), ..Default::default() },
        ..Default::default()
    };
    let large: &[&str] = if street == RIVER { &["33%", "75%", "130%"] } else { &["33%", "75%"] };
    vec![
        way(large, 2, large, 1, 5),
        way(&["33%", "75%"], 1, &["33%", "75%"], 1, 5),
        way(&["33%", "75%"], 1, &["50%"], 1, 5),
        way(&["33%", "75%"], 1, &["50%"], 0, 5),
        way(&["50%"], 1, &["50%"], 0, 4),
        way(&["50%"], 1, &["50%"], 0, 3),
        way(&["50%"], 0, &["50%"], 0, 2),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::winamax::read;

    fn hands() -> Vec<Hand> {
        read(include_str!("../tests/winamax.txt")).hands
    }

    #[test]
    fn everybody_has_a_position() {
        let hands = hands();
        let names = |h: &Hand| {
            let t = h.table().unwrap();
            t.seats.iter().zip(&t.names).map(|(s, n)| format!("{n} {}", s.map_or("-", |p| &h.players[p].name))).collect::<Vec<_>>()
        };
        assert_eq!(names(&hands[0]), ["UTG Alba", "HJ he folds (a lot)", "CO me", "BTN me too", "SB Édouard", "BB x.Y-z"]);
        // The small blind has left, and somebody who has just sat down gets no cards.
        assert_eq!(names(&hands[1]), ["CO Alba", "BTN Édouard", "SB -", "BB me"]);
    }

    #[test]
    fn lists_say_the_most_important_things() {
        let s: Vec<Summary> = hands().iter().map(Hand::summary).collect();
        let short = |s: &Summary| (s.players, s.position.unwrap(), s.played, s.street, s.showdown, s.decisions);
        assert_eq!(short(&s[0]), (6, "CO", true, 3, true, 3));
        assert_eq!(short(&s[1]), (3, "BB", false, 3, false, 4));
        assert_eq!(short(&s[2]), (6, "CO", true, 3, true, 1));
        // 25 + 2200 + 17563 lost; 13020 won with 140 + 1200 + 2400 + 5400.
        assert!((s[0].net + 98.94).abs() < 1e-9 && (s[1].net - 3880.0 / 1200.0).abs() < 1e-9, "{} {}", s[0].net, s[1].net);
        assert!((s[0].stack - 98.94).abs() < 1e-9);
    }

    #[test]
    fn the_solver_plays_the_same_hand() {
        let hands = hands();
        let plan = hands[0].plan(20.0).unwrap();
        // Under the gun folded first. The ante stays in the pot.
        let game = plan.whole.game.as_ref().unwrap();
        assert_eq!((hands[0].gone(), game.stacks.len(), game.ante), (1, 5, 0.15));
        assert!((game.stacks[1] - (19763.0 / 200.0 + 0.15)).abs() < 1e-3, "{:?}", game.stacks);
        let played = plan.whole.played.as_ref().unwrap();
        assert_eq!((&played.line[..], &played.player[..], &played.hand[..]), ("r4.25 r11 f f f c", "CO", "KsAs"));
        // A street at a time, on the cards that came: 25 antes of six players, both blinds and two
        // calls are in the middle.
        let [flop, turn] = &plan.later[..] else { panic!("{:?}", plan.later) };
        let line = |c: &Config| c.played.as_ref().unwrap().line.clone();
        let spot = |c: &Config| c.spot.clone().unwrap();
        assert_eq!((line(flop), line(turn)), ("x x".into(), "a c".into()));
        // Small trees take the time that is given, and less on later streets.
        assert_eq!([&plan.whole, flop, turn].map(|c| c.solve.time), [20.0, 20.0, 12.0]);
        assert_eq!((&spot(flop).board[..], &spot(turn).board[..], spot(flop).names), ("5c6d4c", "5c6d4cKc", vec!["HJ".to_string(), "CO".into()]));
        assert!((spot(flop).pot - 4850.0 / 200.0).abs() < 2e-3 && (spot(turn).stacks[1] - 17563.0 / 200.0).abs() < 2e-3, "{:?}", spot(turn));

        // The big blind plays without a small blind.
        let plan = hands[1].plan(20.0).unwrap();
        assert_eq!((hands[1].gone(), &plan.whole.game.as_ref().unwrap().empty[..]), (1, &["SB".to_string()][..]));
        assert_eq!(plan.whole.played.as_ref().unwrap().line, "c x");
        assert_eq!(plan.later.iter().map(line).collect::<Vec<_>>(), ["x x", "b2 c", "b4.5"]);
        assert_eq!(spot(&plan.later[0]).names, ["BB", "BTN"]);
        assert!((spot(&plan.later[0]).pot - 2820.0 / 1200.0).abs() < 2e-3);

        // Somebody is all-in with the ante. Nothing matters after the last decision.
        let plan = hands[2].plan(20.0).unwrap();
        assert_eq!((hands[2].gone(), &plan.whole.played.as_ref().unwrap().line[..]), (0, "a c c"));
        assert!(plan.later.is_empty());
    }

    #[test]
    fn hands_that_make_no_sense_are_refused() {
        let hand = |change: &dyn Fn(&mut Hand)| {
            let mut h = hands().remove(0);
            change(&mut h);
            h.plan(20.0).map(|_| ()).unwrap_err()
        };
        assert!(hand(&|h| h.hero = None).contains("cards"));
        assert!(hand(&|h| h.actions.retain(|a| a.act != Act::BigBlind)).contains("big blind"));
        assert!(hand(&|h| h.actions.swap(9, 10)).contains("order"));
        assert!(hand(&|h| h.actions.retain(|a| a.player != 2 || a.act.is_forced())).contains("nothing to decide"));
    }
}
