//! Hand histories of Winamax: text files that its client writes while one plays, one per
//! tournament or table. They are in English whatever language the client speaks.

use crate::cards::parse_cards;
use crate::history::{Act, Action, Hand, Player};

/// What the summary of a tournament says about how it went.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    pub place: Option<u32>,
    pub entrants: Option<u32>,
    /// As it is written, e.g. `0.50€` or `Ticket 1€`.
    pub prize: Option<String>,
}

/// Everything in the file of a tournament or a table.
#[derive(Clone, Debug, Default)]
pub struct File {
    /// What is played, e.g. `Kill The Fish`, or the table for money, and the number of the
    /// tournament.
    pub name: String,
    pub number: Option<String>,
    /// As it is written, e.g. `0.22€ + 0.03€`.
    pub buy_in: Option<String>,
    pub hands: Vec<Hand>,
    /// Hands of other games than hold'em, which are left out.
    pub others: usize,
    /// Hands that could not be read, and why.
    pub problems: Vec<String>,
}

const START: &str = "Winamax Poker - ";
/// What the first line says instead of a name where people play for money.
const CASH: &str = "CashGame";

/// Reads all hands of a file. One that is being written may end in the middle of a hand, which
/// is left out until it is complete.
pub fn read(text: &str) -> File {
    let mut file = File::default();
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut starts: Vec<usize> = text.match_indices(START).map(|m| m.0).filter(|&i| i == 0 || text.as_bytes()[i - 1] == b'\n').collect();
    starts.push(text.len());
    for (i, part) in starts.windows(2).map(|w| &text[w[0]..w[1]]).enumerate() {
        let last = i + 2 == starts.len();
        let Some(head) = part.lines().next().and_then(Head::parse) else {
            file.problems.push(format!("hand {}: the first line makes no sense", i + 1));
            continue;
        };
        if file.name.is_empty() {
            (file.name, file.buy_in) = (head.name.clone(), head.buy_in.clone());
        }
        if !head.game.eq_ignore_ascii_case("Holdem no limit") {
            file.others += 1;
            continue;
        }
        match Reader::default().read(&head, part) {
            Ok((hand, number)) => {
                if head.name == CASH {
                    file.name = hand.table.clone();
                }
                file.number = file.number.or(number.filter(|_| head.name != CASH));
                file.hands.push(hand);
            }
            Err(_) if last && !part.contains("*** SUMMARY ***") => {}
            Err(e) => file.problems.push(format!("hand {}: {e}", i + 1)),
        }
    }
    // The client does not always write them in the order in which they were played.
    file.hands.sort_by_key(|h| h.time);
    file
}

/// The first line of a hand.
struct Head {
    name: String,
    buy_in: Option<String>,
    level: Option<u32>,
    id: String,
    game: String,
    /// Ante, if there is one, and blinds.
    stakes: Vec<f64>,
    time: u64,
}

impl Head {
    fn parse(line: &str) -> Option<Head> {
        let (what, rest) = line.strip_prefix(START)?.split_once(" - HandId: #")?;
        let (id, rest) = rest.split_once(" - ")?;
        let (game, date) = rest.rsplit_once(" - ")?;
        let (game, stakes) = game.trim_end().strip_suffix(')')?.rsplit_once(" (")?;
        // Tournament "Kill The Fish" buyIn: 0.22€ + 0.03€ level: 1
        let (name, details) = match what.split_once('"') {
            Some((_, quoted)) => quoted.rsplit_once('"')?,
            None => (what, ""),
        };
        let (buy_in, level) = match details.split_once("level:") {
            Some((buy_in, level)) => (buy_in, level.trim().parse().ok()),
            None => (details, None),
        };
        let buy_in = buy_in.trim().strip_prefix("buyIn:").map(|b| b.trim().to_string());
        Some(Head {
            name: name.trim().into(),
            buy_in: buy_in.filter(|b| !b.is_empty()),
            level,
            id: id.trim().into(),
            game: game.trim().into(),
            stakes: stakes.split('/').map(amount).collect::<Option<_>>()?,
            time: time(date.trim())?,
        })
    }
}

/// A number of chips, or an amount of money.
fn amount(text: &str) -> Option<f64> {
    let digits = text.trim().trim_end_matches(['€', '$']).trim_start_matches(['€', '$']);
    digits.replace(',', ".").parse().ok().filter(|x: &f64| x.is_finite() && *x >= 0.0)
}

/// Seconds since 1970 of `2026/10/09 15:53:49 UTC`.
fn time(text: &str) -> Option<u64> {
    let (date, clock) = text.strip_suffix("UTC").unwrap_or(text).trim().split_once(' ')?;
    let numbers = |s: &str, by: char| s.split(by).map(|n| n.trim().parse::<i64>().ok()).collect::<Option<Vec<_>>>();
    let ([year, month, day], [h, m, s]) = (numbers(date, '/')?.try_into().ok()?, numbers(clock, ':')?.try_into().ok()?);
    if !(1970..3000).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Years begin in March, so that leap days come last.
    let (y, shifted) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * shifted + 2) / 5 + day - 1 - 719_468;
    u64::try_from(days * 86_400 + h * 3600 + m * 60 + s).ok()
}

/// Cards in brackets, as `KsAh`.
fn cards(text: &str) -> Result<String, String> {
    let inside: String = text.chars().filter(|c| !"[] ".contains(*c)).collect();
    parse_cards(&inside)?;
    Ok(inside)
}

#[derive(Default)]
struct Reader {
    players: Vec<Player>,
    actions: Vec<Action>,
    board: String,
    hero: Option<usize>,
    street: u8,
    /// What everybody has put in on this street, and in the whole hand.
    bets: Vec<f64>,
}

impl Reader {
    fn read(mut self, head: &Head, text: &str) -> Result<(Hand, Option<String>), String> {
        let (ante, blinds) = match head.stakes[..] {
            [sb, bb] => (0.0, [sb, bb]),
            [ante, sb, bb] => (ante, [sb, bb]),
            _ => return Err("the blinds make no sense".into()),
        };
        let mut lines = text.lines().skip(1).map(str::trim_end).filter(|l| !l.is_empty());
        let table = lines.next().and_then(Table::parse).ok_or("the line about the table is missing")?;
        let (mut pot, mut rake, mut complete) = (0.0, 0.0, false);
        for line in lines {
            let fail = |what: &str| format!("{what} in '{line}'");
            if let Some(title) = line.strip_prefix("*** ") {
                let (title, rest) = title.split_once(" ***").ok_or_else(|| fail("something is missing"))?;
                match title {
                    "ANTE/BLINDS" => {}
                    "PRE-FLOP" => self.next_street(0),
                    "FLOP" => self.deal(1, rest)?,
                    "TURN" => self.deal(2, rest)?,
                    "RIVER" => self.deal(3, rest)?,
                    "SHOW DOWN" => {}
                    "SUMMARY" => complete = true,
                    _ => return Err(fail("there is an unknown part")),
                }
            } else if complete {
                if let Some(rest) = line.strip_prefix("Total pot ") {
                    let (total, taken) = rest.split_once('|').unwrap_or((rest, ""));
                    pot = amount(total).ok_or_else(|| fail("the pot makes no sense"))?;
                    rake = taken.trim().strip_prefix("Rake ").map_or(Some(0.0), amount).ok_or_else(|| fail("the rake makes no sense"))?;
                }
                // What else comes here was said before.
            } else if self.actions.is_empty() && self.bets.is_empty() && line.starts_with("Seat ") {
                self.players.push(seat(line).ok_or_else(|| fail("the seat makes no sense"))?);
            } else {
                self.bets.resize(self.players.len(), 0.0);
                self.happens(line).map_err(|e| fail(&e))?;
            }
        }
        if !complete {
            return Err("the end is missing".into());
        }
        let hand = Hand {
            id: head.id.clone(),
            time: head.time,
            level: head.level,
            table: table.name,
            seats: table.seats,
            button: table.button,
            blinds,
            ante,
            players: self.players,
            hero: self.hero,
            actions: self.actions,
            board: self.board,
            pot,
            rake,
        };
        Ok((hand, table.tournament))
    }

    fn next_street(&mut self, street: u8) {
        self.street = street;
        if street > 0 {
            self.bets.fill(0.0);
        }
    }

    fn deal(&mut self, street: u8, text: &str) -> Result<(), String> {
        self.board = cards(text)?;
        if self.board.len() != 2 * (street as usize + 2) {
            return Err(format!("'{text}' is not the board of that street"));
        }
        self.next_street(street);
        Ok(())
    }

    /// Something that a player does or gets.
    fn happens(&mut self, line: &str) -> Result<(), String> {
        if let Some(rest) = line.strip_prefix("Dealt to ") {
            let (name, dealt) = rest.rsplit_once(" [").ok_or("cards are missing")?;
            let hero = self.players.iter().position(|p| p.name == name).ok_or("there is an unknown player")?;
            self.players[hero].cards = Some(cards(dealt)?);
            self.hero = Some(hero);
            return Ok(());
        }
        // Names can have spaces, and one can begin like another.
        let fits = |p: &Player| line.strip_prefix(&p.name[..]).is_some_and(|rest| rest.starts_with(' '));
        let found = (0..self.players.len()).filter(|&i| fits(&self.players[i])).max_by_key(|&i| self.players[i].name.len());
        let player = found.ok_or("there is an unknown player")?;
        let what = &line[self.players[player].name.len() + 1..];
        let (what, all_in) = what.strip_suffix(" and is all-in").map_or((what, false), |w| (w, true));
        let (verb, rest) = what.split_once(' ').unwrap_or((what, ""));
        let chips = |text: &str| amount(text).ok_or("an amount makes no sense");
        let (act, chips) = match verb {
            "folds" => (Act::Fold, 0.0),
            "checks" => (Act::Check, 0.0),
            "calls" => (Act::Call, chips(rest)?),
            "bets" => (Act::Bet, chips(rest)?),
            // raises 650 to 850
            "raises" => (Act::Raise, chips(rest.rsplit_once(" to ").ok_or("an amount is missing")?.1)? - self.bets[player]),
            "posts" => {
                let (blind, posted) = rest.rsplit_once(' ').ok_or("an amount is missing")?;
                let act = match blind {
                    "ante" => Act::Ante,
                    "small blind" => Act::SmallBlind,
                    "big blind" => Act::BigBlind,
                    _ => return Err("something unknown is posted".into()),
                };
                (act, chips(posted)?)
            }
            "shows" => {
                let (shown, name) = rest.split_once(']').ok_or("cards are missing")?;
                self.players[player].cards = Some(cards(shown)?);
                self.players[player].shown = Some(name.trim().trim_start_matches('(').trim_end_matches(')').into());
                return Ok(());
            }
            "collected" => {
                self.players[player].won += chips(rest.split_once(" from ").ok_or("an amount is missing")?.0)?;
                return Ok(());
            }
            _ => return Err("something unknown happens".into()),
        };
        if act != Act::Ante {
            self.bets[player] += chips;
        }
        let to = if act == Act::Ante { chips } else { self.bets[player] };
        self.actions.push(Action { street: self.street, player, act, chips, to, all_in });
        Ok(())
    }
}

/// `Seat 1: Somebody (30987, 0.16€ bounty)`
fn seat(line: &str) -> Option<Player> {
    let (number, rest) = line.strip_prefix("Seat ")?.split_once(": ")?;
    let (name, money) = rest.strip_suffix(')')?.rsplit_once(" (")?;
    let (stack, bounty) = money.split_once(", ").map_or((money, None), |(s, b)| (s, b.strip_suffix(" bounty")));
    Some(Player {
        seat: number.parse().ok()?,
        name: name.into(),
        stack: amount(stack)?,
        bounty: bounty.map(str::to_string),
        cards: None,
        shown: None,
        won: 0.0,
    })
}

/// `Table: 'Kill The Fish(1182020294)#034' 6-max (real money) Seat #4 is the button`
struct Table {
    name: String,
    tournament: Option<String>,
    seats: u8,
    button: u8,
}

impl Table {
    fn parse(line: &str) -> Option<Table> {
        let (name, rest) = line.strip_prefix("Table: '")?.rsplit_once("' ")?;
        let (_, tail) = name.rsplit_once('(').unwrap_or(("", ""));
        let number = tail.split_once(')').map(|(n, _)| n).filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        Some(Table {
            name: name.into(),
            tournament: number.map(str::to_string),
            seats: rest.split_once("-max")?.0.trim().parse().ok()?,
            button: rest.rsplit_once("Seat #")?.1.split(' ').next()?.parse().ok()?,
        })
    }
}

/// Reads the file with the summary of a tournament. If one entered again, the last entry counts.
pub fn read_summary(text: &str) -> Outcome {
    let last = text.rfind("Winamax Poker - Tournament summary").map_or(text, |i| &text[i..]);
    let mut out = Outcome::default();
    for line in last.lines().map(str::trim) {
        if let Some(n) = line.strip_prefix("Registered players :") {
            out.entrants = n.trim().parse().ok();
        } else if let Some(place) = line.strip_prefix("You finished in ") {
            out.place = place.trim_end_matches(|c: char| !c.is_ascii_digit()).parse().ok();
        } else if let Some(prize) = line.strip_prefix("You won ") {
            out.prize = Some(prize.trim().into());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const HAND: &str = include_str!("../tests/winamax.txt");

    #[test]
    fn hands_are_read() {
        let file = read(HAND);
        assert!(file.problems.is_empty(), "{:?}", file.problems);
        assert_eq!((&file.name[..], file.number.as_deref(), file.buy_in.as_deref()), ("Sunday \"Big\" Déj", Some("123456789"), Some("0.22€ + 0.03€")));
        // The Omaha hand is left out, and so is the last one, which is still being played.
        assert_eq!((file.hands.len(), file.others), (3, 1));
        let h = &file.hands[0];
        assert_eq!((&h.id[..], h.time, h.level, h.button, h.seats), ("42-7-1791561229", 1_791_561_229, Some(1), 4, 6));
        assert_eq!((h.ante, h.blinds, h.pot, h.rake, &h.board[..]), (25.0, [100.0, 200.0], 40_163.0, 0.0, "5c6d4cKcAc"));
        let hero = &h.players[h.hero.unwrap()];
        assert_eq!((&hero.name[..], hero.cards.as_deref(), hero.bounty.as_deref()), ("me", Some("KsAs"), Some("0.11€")));
        // Names can contain anything, also what looks like an action.
        assert!(h.players.iter().any(|p| p.name == "he folds (a lot)"));
        // A raise adds what is missing to its total.
        let raise = h.actions.iter().find(|a| a.act == Act::Raise && a.player == h.hero.unwrap()).unwrap();
        assert_eq!((raise.chips, raise.to, raise.all_in), (2200.0, 2200.0, false));
        assert_eq!(h.players.iter().map(|p| p.won).sum::<f64>(), h.pot);
    }

    #[test]
    fn everything_paid_in_is_paid_out() {
        for h in &read(HAND).hands {
            let paid: f64 = h.actions.iter().map(|a| a.chips).sum();
            assert_eq!((paid, h.players.iter().map(|p| p.won).sum::<f64>() + h.rake), (h.pot, h.pot), "{}", h.id);
        }
    }

    #[test]
    fn hands_are_in_order() {
        let (first, rest) = HAND.split_at(HAND.match_indices(START).nth(1).unwrap().0);
        let ids = |text: &str| read(text).hands.iter().map(|h| h.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&format!("{}\n\n{first}", rest.rsplit_once(START).unwrap().0)), ids(HAND));
    }

    #[test]
    fn money_counts_like_chips() {
        let text = "Winamax Poker - CashGame - HandId: #7-223-1285031451 - Holdem no limit (0.02€/0.05€) - 2010/09/21 03:10:51 UTC\n\
            Table: 'Nice (05)' 5-max (real money) Seat #5 is the button\nSeat 2: Alba (2€)\nSeat 4: me (5.35€)\nSeat 5: Bo (4.95€)\n\
            *** ANTE/BLINDS ***\nAlba posts small blind 0.02€\nme posts big blind 0.05€\nDealt to me [Ah Ad]\n*** PRE-FLOP *** \n\
            Bo raises 0.10€ to 0.15€\nAlba folds\nme raises 0.35€ to 0.50€\nBo calls 0.35€\n*** FLOP *** [2c 7d Jh]\n\
            me bets 0.60€\nBo folds\nme collected 1.57€ from pot\n*** SUMMARY ***\nTotal pot 1.57€ | Rake 0.05€\nBoard: [2c 7d Jh]\n";
        let file = read(text);
        let [hand] = &file.hands[..] else { panic!("{:?}", file.problems) };
        assert_eq!((&file.name[..], file.number.as_deref(), hand.blinds, hand.rake), ("Nice (05)", None, [0.02, 0.05], 0.05));
        // 0.02 and 0.50 twice, and a bet that nobody called.
        assert!((hand.actions.iter().map(|a| a.chips).sum::<f64>() - 1.62).abs() < 1e-9);
        assert!((hand.summary().stack - 107.0).abs() < 1e-9);
        assert_eq!(hand.plan(1.0).unwrap().whole.played.unwrap().line, "r3 f r10 c");
    }

    #[test]
    fn mistakes_are_told_and_do_not_spoil_the_rest() {
        let broken = HAND.replacen("me checks", "me wonders", 1);
        let file = read(&broken);
        assert_eq!((file.hands.len(), file.problems.len()), (2, 1));
        assert!(file.problems[0].contains("something unknown happens in 'me wonders'"), "{:?}", file.problems);
        assert!(read("").hands.is_empty() && read("nonsense\n\nmore").problems.is_empty());
    }

    #[test]
    fn times_are_counted_from_1970() {
        assert_eq!(time("1970/01/01 00:00:00 UTC"), Some(0));
        assert_eq!(time("2000/03/01 00:00:01 UTC"), Some(951_868_801));
        assert_eq!(time("2026/10/09 15:53:49 UTC"), Some(1_791_561_229));
        assert_eq!((time("2026/13/01 00:00:00"), time("yesterday")), (None, None));
    }

    #[test]
    fn summaries_tell_how_it_went() {
        let text = "Winamax Poker - Tournament summary : Déj(1)\nRegistered players : 9\nYou finished in 8th place\n\n\
            Winamax Poker - Tournament summary : Déj(1)\r\nRegistered players : 12\r\nYou finished in 3rd place\r\nYou won 1.50€ + Bounty 0.20€\r\n";
        assert_eq!(read_summary(text), Outcome { place: Some(3), entrants: Some(12), prize: Some("1.50€ + Bounty 0.20€".into()) });
    }
}
