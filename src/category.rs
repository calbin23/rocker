//! What a hand has on a board, in the terms players use: made hands and draws.

use crate::cards::*;
use serde::Serialize;

/// Made hands from best to worst.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[repr(u8)]
pub enum Made {
    StraightFlush,
    Quads,
    FullHouse,
    Flush,
    Straight,
    /// Three of a kind with a pocket pair, and with one hole card.
    Set,
    Trips,
    TwoPair,
    Overpair,
    TopPair,
    /// A pocket pair between the two highest board ranks.
    UnderTopPair,
    SecondPair,
    ThirdPair,
    LowPair,
    AceHigh,
    KingHigh,
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[repr(u8)]
pub enum Draw {
    /// A flush draw together with a straight draw.
    Combo,
    Flush,
    /// Eight outs to a straight: open-ended or two gutshots.
    OpenEnded,
    Gutshot,
    BackdoorFlush,
    None,
}

impl Made {
    pub const ALL: [Made; 17] = [
        Made::StraightFlush,
        Made::Quads,
        Made::FullHouse,
        Made::Flush,
        Made::Straight,
        Made::Set,
        Made::Trips,
        Made::TwoPair,
        Made::Overpair,
        Made::TopPair,
        Made::UnderTopPair,
        Made::SecondPair,
        Made::ThirdPair,
        Made::LowPair,
        Made::AceHigh,
        Made::KingHigh,
        Made::Nothing,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Made::StraightFlush => "straight flush",
            Made::Quads => "four of a kind",
            Made::FullHouse => "full house",
            Made::Flush => "flush",
            Made::Straight => "straight",
            Made::Set => "set",
            Made::Trips => "trips",
            Made::TwoPair => "two pair",
            Made::Overpair => "overpair",
            Made::TopPair => "top pair",
            Made::UnderTopPair => "pair under top",
            Made::SecondPair => "second pair",
            Made::ThirdPair => "third pair",
            Made::LowPair => "low pair",
            Made::AceHigh => "ace high",
            Made::KingHigh => "king high",
            Made::Nothing => "no made hand",
        }
    }
}

impl Draw {
    pub const ALL: [Draw; 6] =
        [Draw::Combo, Draw::Flush, Draw::OpenEnded, Draw::Gutshot, Draw::BackdoorFlush, Draw::None];

    pub fn name(self) -> &'static str {
        match self {
            Draw::Combo => "combo draw",
            Draw::Flush => "flush draw",
            Draw::OpenEnded => "open-ended straight draw",
            Draw::Gutshot => "gutshot",
            Draw::BackdoorFlush => "backdoor flush draw",
            Draw::None => "no draw",
        }
    }
}

/// Bit masks of ranks that form a straight, the ace also counting as the lowest card.
fn straights() -> impl Iterator<Item = u16> {
    (0..9).map(|low| 0x1F << low).chain([0x100F])
}

/// Classifies a hand on a flop, turn or river. The hand must not share cards with the board.
pub fn categorize(board: &[Card], combo: usize) -> (Made, Draw) {
    let hole = COMBOS[combo].map(Card);
    let ranks = hole.map(|c| c.rank());
    let mut counts = [0u8; 13];
    let mut on_board = [0u8; 13];
    let mut suits = [0u16; 4];
    for (i, c) in hole.iter().chain(board).enumerate() {
        counts[c.rank() as usize] += 1;
        on_board[c.rank() as usize] += (i >= 2) as u8;
        suits[c.suit() as usize] |= 1 << c.rank();
    }
    let mask = |counts: &[u8; 13]| (0..13).fold(0u16, |m, r| m | ((counts[r] > 0) as u16) << r);
    let (all, public) = (mask(&counts), mask(&on_board));
    let has_straight = |ranks: u16| straights().any(|s| ranks & s == s);

    // Only hands that use a hole card count; what is on the board belongs to everybody.
    let flush = (0..4).find(|&s| suits[s].count_ones() >= 5 && hole.iter().any(|c| c.suit() as usize == s));
    let pair_with = |r: u8| on_board[r as usize] > 0;
    let pocket = ranks[0] == ranks[1];
    let quads = ranks.iter().any(|&r| counts[r as usize] == 4);
    let trips = ranks.iter().any(|&r| counts[r as usize] == 3);
    let own_pairs = if pocket { 1 } else { ranks.iter().filter(|&&r| pair_with(r)).count() };
    let groups = |n: u8| counts.iter().filter(|&&c| c >= n).count();
    let full_house = groups(3) > 0 && groups(2) > 1 && (trips || own_pairs > 0);

    let made = if flush.is_some_and(|s| has_straight(suits[s])) {
        Made::StraightFlush
    } else if quads {
        Made::Quads
    } else if full_house {
        Made::FullHouse
    } else if flush.is_some() {
        Made::Flush
    } else if has_straight(all) && !(has_straight(public) && best_straight(all) == best_straight(public)) {
        Made::Straight
    } else if trips {
        if pocket { Made::Set } else { Made::Trips }
    } else if own_pairs == 2 {
        Made::TwoPair
    } else if own_pairs == 1 {
        let rank = if pocket || pair_with(ranks[0]) { ranks[0] } else { ranks[1] };
        let higher = (public >> (rank + 1)).count_ones();
        match (pocket, higher) {
            (true, 0) => Made::Overpair,
            (true, 1) => Made::UnderTopPair,
            (false, 0) => Made::TopPair,
            (false, 1) => Made::SecondPair,
            (false, 2) => Made::ThirdPair,
            _ => Made::LowPair,
        }
    } else if ranks.contains(&12) {
        Made::AceHigh
    } else if ranks.contains(&11) {
        Made::KingHigh
    } else {
        Made::Nothing
    };

    if board.len() >= 5 || made <= Made::Flush {
        return (made, Draw::None);
    }
    let own_suit = |s: usize| hole.iter().any(|c| c.suit() as usize == s);
    let flush_draw = (0..4).any(|s| suits[s].count_ones() == 4 && own_suit(s));
    // Ranks that would complete a straight, but not one that is there for everybody.
    let outs = (0..13)
        .filter(|&r| all >> r & 1 == 0 && has_straight(all | 1 << r) && !has_straight(public | 1 << r))
        .count();
    let straight_draw = made > Made::Straight && outs > 0;
    let draw = match (flush_draw, straight_draw) {
        (true, true) => Draw::Combo,
        (true, false) => Draw::Flush,
        (false, true) if outs >= 2 => Draw::OpenEnded,
        (false, true) => Draw::Gutshot,
        _ if board.len() == 3 && (0..4).any(|s| suits[s].count_ones() == 3 && own_suit(s)) => Draw::BackdoorFlush,
        _ => Draw::None,
    };
    (made, draw)
}

fn best_straight(ranks: u16) -> Option<u32> {
    // The wheel's highest bit is the ace, so compare the second highest card there.
    straights().filter(|s| ranks & s == *s).map(|s| if s == 0x100F { 3 } else { s.ilog2() }).max()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn check(board: &str, hand: &str, made: Made, draw: Draw) {
        let cards = parse_cards(hand).unwrap();
        let got = categorize(&parse_cards(board).unwrap(), combo_index(cards[0], cards[1]));
        assert_eq!(got, (made, draw), "{hand} on {board}");
    }

    #[test]
    fn hands_are_named_like_players_do() {
        let board = "Ks9s4h";
        for (hand, made, draw) in [
            ("AsAd", Made::Overpair, Draw::BackdoorFlush),
            ("KdQd", Made::TopPair, Draw::None),
            ("QdQh", Made::UnderTopPair, Draw::None),
            ("As9d", Made::SecondPair, Draw::BackdoorFlush),
            ("Ad4d", Made::ThirdPair, Draw::None),
            ("2d2c", Made::LowPair, Draw::None),
            ("8c8d", Made::LowPair, Draw::None),
            ("4d4c", Made::Set, Draw::None),
            ("Kd9d", Made::TwoPair, Draw::None),
            ("As2s", Made::AceHigh, Draw::Flush),
            ("QsJs", Made::Nothing, Draw::Combo),
            ("QdJd", Made::Nothing, Draw::Gutshot),
            ("KdTh", Made::TopPair, Draw::None),
        ] {
            check(board, hand, made, draw);
        }
        check("Jh9s4h", "QdTd", Made::Nothing, Draw::OpenEnded);
        // Two gutshots: a seven or a jack.
        check("Ts8d6c", "9h7h", Made::Straight, Draw::None);
        check("Qs9d8c", "Th6h", Made::Nothing, Draw::OpenEnded);
        check("As3d4c", "5h2h", Made::Straight, Draw::None);
        check("As3d4c", "5hKh", Made::KingHigh, Draw::Gutshot);
        check("As3d4c", "5hKh", Made::KingHigh, Draw::Gutshot);
    }

    #[test]
    fn shared_cards_do_not_count() {
        check("KsKd4h", "AhQd", Made::AceHigh, Draw::None);
        check("KsKd4h", "Kh4d", Made::FullHouse, Draw::None);
        check("KsKd4h", "KhQd", Made::Trips, Draw::None);
        check("KsKd4h4c2d", "AhQd", Made::AceHigh, Draw::None);
        check("KsKdKh4c2d", "AhQd", Made::AceHigh, Draw::None);
        check("KsKdKh4c2d", "4hQd", Made::FullHouse, Draw::None);
        check("KsKdKh4c2d", "KcQd", Made::Quads, Draw::None);
        check("5s6d7h8c9d", "AhQd", Made::AceHigh, Draw::None);
        check("5s6d7h8c9d", "ThQd", Made::Straight, Draw::None);
        check("AsJs7s4s2s", "KdQd", Made::KingHigh, Draw::None);
        check("AsJs7s4s2s", "KsQd", Made::Flush, Draw::None);
        check("5s6s7s8sKd", "9s2d", Made::StraightFlush, Draw::None);
        check("5s6s7s8sKd", "2s3d", Made::Flush, Draw::None);
        check("9s9d4h4c", "4s9h", Made::FullHouse, Draw::None);
    }
}
