//! Solve configuration (TOML).
//!
//! A file has either a `[game]` section (a hand from preflop on, 2-9 players) or a
//! `[spot]` section (a flop, turn or river situation with given ranges).

use crate::betting::MAX_PLAYERS;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Configurations to start from, with a name for each.
pub const EXAMPLES: [(&str, &str); 7] = [
    ("heads-up", include_str!("../examples/heads-up.toml")),
    ("six-max", include_str!("../examples/six-max.toml")),
    ("nine-max", include_str!("../examples/nine-max.toml")),
    ("push-fold", include_str!("../examples/push-fold.toml")),
    ("icm", include_str!("../examples/icm.toml")),
    ("flop", include_str!("../examples/flop.toml")),
    ("multiway", include_str!("../examples/multiway.toml")),
];

/// Internal chip resolution: every amount is an integer number of 1/1000 big blinds.
pub const UNITS_PER_BB: f64 = 1000.0;

/// Most big blinds that may be in play. Sums of twice as many chips still fit into an `i32`.
const MAX_BIG_BLINDS: f64 = 1e6;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game: Option<GameConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spot: Option<SpotConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icm: Option<IcmConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rake: Option<RakeConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub played: Option<PlayedConfig>,
    #[serde(default)]
    pub preflop: PreflopConfig,
    #[serde(default)]
    pub postflop: PostflopConfig,
    #[serde(default)]
    pub abstraction: AbstractionConfig,
    #[serde(default)]
    pub solve: SolveConfig,
}

/// A full hand. Seats are listed in preflop acting order, so the small and big blind come
/// last (heads-up: small blind/button first, big blind second).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameConfig {
    pub stacks: Vec<f64>,
    #[serde(default = "default_blinds")]
    pub blinds: [f64; 2],
    /// Ante paid by every player.
    #[serde(default)]
    pub ante: f64,
    /// Single ante paid by the big blind.
    #[serde(default)]
    pub bb_ante: f64,
    /// Positions whose seats are empty, such as a small blind who was knocked out the hand
    /// before. They pay nothing and are out from the start; whatever their stack is, it is not
    /// used.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub empty: Vec<String>,
}

/// A postflop situation. Players are listed in acting order (out of position first). Some may be
/// all-in already, with nothing left in their stack.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpotConfig {
    pub board: String,
    pub pot: f64,
    pub stacks: Vec<f64>,
    pub ranges: Vec<String>,
    /// What to call the players, e.g. `["BB", "BTN"]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
    /// Size of the big blind in the units of `pot` and `stacks`; it is the minimum bet.
    #[serde(default = "one")]
    pub big_blind: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IcmConfig {
    /// Prizes from first place down.
    pub payouts: Vec<f64>,
    /// Stacks of everyone still in the tournament who is not dealt into this hand.
    #[serde(default)]
    pub others: Vec<f64>,
    /// Shorthand for large fields: `[count, stack]` groups added to `others`.
    #[serde(default)]
    pub field: Vec<(usize, f64)>,
    /// What knocking out each player of this hand pays at once, in the unit of the payouts.
    /// In progressive knockouts this is the half that is paid out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bounties: Vec<f64>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RakeConfig {
    pub percent: f64,
    /// Largest rake taken from one pot (same units as the stacks).
    #[serde(default = "f64_max", skip_serializing_if = "is_f64_max")]
    pub cap: f64,
    /// No rake when the hand ends before a flop is dealt.
    #[serde(default = "yes")]
    pub no_flop_no_drop: bool,
}

/// A hand that was really played. The tree holds its line, whatever sizes and limits the rest of
/// the configuration sets, and the sampling engine learns what comes after every step of it, even
/// after those that a good player would never take.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PlayedConfig {
    /// What the players did, in order: `f` (fold), `x` (check), `c` (call), `a` (all-in), or `b`
    /// and `r` with the total bet of the street in big blinds, e.g. `f r2.5 c f`.
    pub line: String,
    /// All cards that came, also those after the last street of the line.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub board: String,
    /// Whose decisions are judged, by position, and what that player held.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub player: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub hand: String,
    /// Which hand it is, for those who keep a list of them.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Limp {
    /// Nobody may enter the pot by just calling the big blind.
    None,
    /// Only the small blind may complete.
    Sb,
    All,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PreflopConfig {
    /// The hand ends with the betting before the flop: the hands of those still in are compared
    /// on a random board, as if everybody checked from then on.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub only: bool,
    pub limp: Limp,
    pub open: Sizes,
    /// Open sizes for particular positions, e.g. `open_by_position = { SB = ["3bb"] }`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub open_by_position: BTreeMap<String, Sizes>,
    #[serde(rename = "3bet")]
    pub threebet: Sizes,
    /// Used instead of `3bet` when the raiser will be out of position to the opener.
    #[serde(rename = "3bet_oop", skip_serializing_if = "Option::is_none")]
    pub threebet_oop: Option<Sizes>,
    #[serde(rename = "4bet")]
    pub fourbet: Sizes,
    #[serde(rename = "4bet_oop", skip_serializing_if = "Option::is_none")]
    pub fourbet_oop: Option<Sizes>,
    /// Fifth bet and beyond.
    #[serde(rename = "5bet")]
    pub fivebet: Sizes,
    /// A raise that puts in at least this share of the remaining stack becomes all-in.
    pub allin_threshold: f64,
    /// Always offer all-in when the effective stack is at most this many big blinds.
    pub allin_below: f64,
    /// Calls that would take more players than this to the flop are not offered.
    /// Calling an all-in is possible beyond that.
    pub max_flop_players: usize,
    /// The same for calls of an all-in. With many short stacks, leaving out what hardly ever
    /// happens makes the tree a lot smaller.
    #[serde(skip_serializing_if = "is_table")]
    pub max_allin_players: usize,
    /// Players who have not voluntarily put money in may still call when there have been
    /// at most this many raises.
    pub cold_call_raises: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct StreetSizes {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bet: Option<Sizes>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raise: Option<Sizes>,
    /// Bets into the previous street's aggressor; same as `bet` if omitted, `[]` for none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub donk: Option<Sizes>,
    /// Raises allowed per street after the first bet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_raises: Option<usize>,
}

/// Sizes are looked up in `multiway` (with three or more players), then the street, then
/// the top level.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PostflopConfig {
    pub bet: Sizes,
    pub raise: Sizes,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub donk: Option<Sizes>,
    pub max_raises: usize,
    /// A bet that puts in at least this share of the remaining stack becomes all-in.
    pub allin_threshold: f64,
    /// Always offer all-in when the stack-to-pot ratio is at most this.
    pub allin_spr: f64,
    /// With more players than this in the pot, everybody checks.
    #[serde(skip_serializing_if = "is_table")]
    pub max_players: usize,
    pub flop: StreetSizes,
    pub turn: StreetSizes,
    pub river: StreetSizes,
    pub multiway: StreetSizes,
}

/// Number of hand buckets per street for the sampling engine. A spot never merges hands on its
/// first street, and with 0 not on a later one either; its buckets are made for its own board.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct AbstractionConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flop: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub river: Option<usize>,
}

impl AbstractionConfig {
    /// Buckets on flop, turn and river for a solve that starts on `first_street`; 0 where every
    /// hand is on its own.
    pub fn counts(&self, first_street: u8) -> [usize; 3] {
        let given = [self.flop, self.turn, self.river];
        if first_street == 0 {
            return std::array::from_fn(|i| given[i].unwrap_or([1024, 512, 256][i]));
        }
        std::array::from_fn(|i| if i < first_street as usize { 0 } else { given[i].unwrap_or(512) })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    /// Exact for heads-up postflop spots, sampling otherwise.
    Auto,
    Exact,
    Sampling,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct SolveConfig {
    pub engine: Engine,
    /// Stop once exploitability falls below this percentage of the pot (exact engine).
    pub target: f64,
    /// Upper limit on iterations (exact engine).
    pub max_iterations: u32,
    /// The same as `target` for the sampling engine, which has to train counter-strategies now
    /// and then to find out; 0 means that it does not.
    pub sampling_target: f64,
    /// Upper limit on random deals (sampling engine); 0 means none.
    pub max_deals: u64,
    /// Time limit in seconds; 0 means none, or five minutes for the sampling engine if nothing
    /// else tells it when to stop.
    pub time: f64,
    /// Worker threads; 0 uses every logical core.
    pub threads: usize,
    /// Store the exact engine's tables in 16-bit floats: half the memory, but accuracy ends at
    /// about 0.05% of the pot. If omitted, the target decides.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compress: Option<bool>,
    /// Seconds between checkpoints while solving to a file; 0 disables them.
    pub checkpoint: f64,
    /// Upper limit on solver memory in GiB; 0 uses 85% of what is available.
    pub max_memory: f64,
    pub seed: u64,
}

fn default_blinds() -> [f64; 2] {
    [0.5, 1.0]
}
fn one() -> f64 {
    1.0
}
fn f64_max() -> f64 {
    f64::MAX
}
fn is_f64_max(x: &f64) -> bool {
    *x == f64::MAX
}
fn yes() -> bool {
    true
}
fn is_table(players: &usize) -> bool {
    *players >= MAX_PLAYERS
}

impl Default for PreflopConfig {
    fn default() -> Self {
        PreflopConfig {
            only: false,
            limp: Limp::Sb,
            open: Sizes::parse(&["2.5bb+1bb"]),
            open_by_position: BTreeMap::new(),
            threebet: Sizes::parse(&["3x+1x"]),
            threebet_oop: Some(Sizes::parse(&["4x+1x"])),
            fourbet: Sizes::parse(&["2.3x"]),
            fourbet_oop: None,
            fivebet: Sizes::parse(&["allin"]),
            allin_threshold: 0.5,
            allin_below: 20.0,
            max_flop_players: 3,
            max_allin_players: MAX_PLAYERS,
            cold_call_raises: 1,
        }
    }
}

impl Default for PostflopConfig {
    fn default() -> Self {
        PostflopConfig {
            bet: Sizes::parse(&["50%"]),
            raise: Sizes::parse(&["60%"]),
            donk: None,
            max_raises: 2,
            allin_threshold: 0.67,
            allin_spr: 1.5,
            max_players: MAX_PLAYERS,
            flop: StreetSizes::default(),
            turn: StreetSizes::default(),
            river: StreetSizes::default(),
            multiway: StreetSizes::default(),
        }
    }
}

impl Default for SolveConfig {
    fn default() -> Self {
        SolveConfig {
            engine: Engine::Auto,
            target: 0.3,
            max_iterations: 1000,
            sampling_target: 0.0,
            max_deals: 0,
            time: 0.0,
            threads: 0,
            compress: None,
            checkpoint: 300.0,
            max_memory: 0.0,
            seed: 1,
        }
    }
}

/// One bet or raise size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SizeKind {
    /// Fraction of the pot (after calling, for raises): `75%`.
    Pot(f64),
    /// Multiple of the bet being raised: `3x`.
    Multiple(f64),
    /// Raise or bet to this many big blinds: `2.5bb`.
    BigBlinds(f64),
    /// Equal pot fractions over the given number of streets that end up all-in: `geo`, `geo2`.
    /// `None` counts the streets left.
    Geometric(Option<u32>),
    AllIn,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub kind: SizeKind,
    /// Added once per caller or limper already in the pot, in the unit of `kind`: `3x+1x`.
    pub per_caller: f64,
}

impl Size {
    pub fn parse(text: &str) -> Result<Size, String> {
        let t = text.trim().to_ascii_lowercase();
        let err = || format!("'{text}' is not a bet size (try 75%, 3x, 2.5bb, geo or allin)");
        if matches!(t.as_str(), "allin" | "all-in" | "ai" | "a") {
            return Ok(Size { kind: SizeKind::AllIn, per_caller: 0.0 });
        }
        if let Some(streets) = t.strip_prefix("geo") {
            let streets = match streets {
                "" => None,
                s => Some(s.parse().ok().filter(|n| (1..=3).contains(n)).ok_or_else(err)?),
            };
            return Ok(Size { kind: SizeKind::Geometric(streets), per_caller: 0.0 });
        }
        let (main, extra) = t.split_once('+').map_or((t.as_str(), None), |(m, e)| (m.trim(), Some(e.trim())));
        let unit = ["bb", "x", "%"].into_iter().find(|u| main.ends_with(u)).ok_or_else(err)?;
        let number = |s: &str| -> Result<f64, String> {
            let v: f64 = s.strip_suffix(unit).ok_or_else(err)?.trim().parse().map_err(|_| err())?;
            if v > 0.0 && v.is_finite() { Ok(v) } else { Err(err()) }
        };
        let value = number(main)?;
        let per_caller = extra.map(number).transpose()?.unwrap_or(0.0);
        let (kind, scale) = match unit {
            "bb" => (SizeKind::BigBlinds(value), 1.0),
            "x" => (SizeKind::Multiple(value), 1.0),
            _ => (SizeKind::Pot(value / 100.0), 0.01),
        };
        Ok(Size { kind, per_caller: per_caller * scale })
    }
}

impl std::fmt::Display for Size {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let round = |v: f64| (v * 1e6).round() / 1e6;
        let (unit, scale) = match self.kind {
            SizeKind::Pot(v) => {
                write!(f, "{}%", round(v * 100.0))?;
                ("%", 100.0)
            }
            SizeKind::Multiple(v) => {
                write!(f, "{}x", round(v))?;
                ("x", 1.0)
            }
            SizeKind::BigBlinds(v) => {
                write!(f, "{}bb", round(v))?;
                ("bb", 1.0)
            }
            SizeKind::Geometric(None) => return write!(f, "geo"),
            SizeKind::Geometric(Some(n)) => return write!(f, "geo{n}"),
            SizeKind::AllIn => return write!(f, "allin"),
        };
        if self.per_caller > 0.0 {
            write!(f, "+{}{unit}", round(self.per_caller * scale))?;
        }
        Ok(())
    }
}

/// A list of sizes, written in TOML as `["33%", "75%"]` or a single string.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sizes(pub Vec<Size>);

impl Sizes {
    fn parse(items: &[&str]) -> Sizes {
        Sizes(items.iter().map(|s| Size::parse(s).expect("built-in size")).collect())
    }
}

impl Serialize for Sizes {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.0.iter().map(|x| x.to_string()))
    }
}

impl<'de> Deserialize<'de> for Sizes {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            One(String),
            Many(Vec<String>),
        }
        let items = match Raw::deserialize(d)? {
            Raw::One(s) => s.split(',').map(str::to_string).filter(|s| !s.trim().is_empty()).collect(),
            Raw::Many(v) => v,
        };
        items.iter().map(|s| Size::parse(s)).collect::<Result<_, _>>().map(Sizes).map_err(serde::de::Error::custom)
    }
}

impl Config {
    pub fn from_toml(text: &str) -> Result<Config, String> {
        let config: Config = toml::from_str(text).map_err(|e| e.to_string())?;
        config.validate()?;
        Ok(config)
    }

    /// A file that says the same, without sections that have nothing to say.
    pub fn to_toml(&self) -> String {
        let text = toml::to_string(self).expect("configuration is always serialisable");
        let useful = |section: &&str| section.trim().contains('\n') && !(self.spot.is_some() && section.starts_with("[preflop]"));
        text.trim_end().split("\n\n").filter(useful).collect::<Vec<_>>().join("\n\n") + "\n"
    }

    pub fn validate(&self) -> Result<(), String> {
        let positive = |name: &str, v: &[f64]| match v.iter().all(|x| x.is_finite() && *x > 0.0) {
            true => Ok(()),
            false => Err(format!("{name} must be positive")),
        };
        let countable = |chips: f64, setting: &str| match chips / self.big_blind() <= MAX_BIG_BLINDS {
            true => Ok(()),
            false => Err(format!(
                "more than {MAX_BIG_BLINDS} big blinds are in play; if amounts are in chips, set `{setting}` in chips too"
            )),
        };
        match (&self.game, &self.spot) {
            (Some(game), None) => {
                let n = game.stacks.len();
                if !(2..=MAX_PLAYERS).contains(&n) {
                    return Err(format!("[game] needs 2 to {MAX_PLAYERS} stacks, found {n}"));
                }
                positive("stacks", &game.stacks)?;
                positive("the big blind", &[game.blinds[1]])?;
                countable(game.stacks.iter().sum(), "blinds")?;
                if !(0.0..=game.blinds[1]).contains(&game.blinds[0]) {
                    return Err("the small blind must be between 0 and the big blind".into());
                }
                if ![game.ante, game.bb_ante].iter().all(|a| a.is_finite() && *a >= 0.0) {
                    return Err("antes must be numbers and cannot be negative".into());
                }
                if game.stacks.iter().any(|s| *s <= game.ante) {
                    return Err("every stack must be larger than the ante".into());
                }
                let names = position_names(n);
                if let Some(bad) = self.preflop.open_by_position.keys().find(|k| !names.contains(&k.as_str())) {
                    return Err(format!("open_by_position: unknown position '{bad}' (use {})", names.join(", ")));
                }
                if let Some(bad) = game.empty.iter().find(|e| !names[..n - 1].contains(&e.as_str())) {
                    return Err(format!("the seat of '{bad}' cannot be empty (use {})", names[..n - 1].join(", ")));
                }
                if game.empty.iter().collect::<std::collections::BTreeSet<_>>().len() + 2 > n {
                    return Err("at least two seats must be taken".into());
                }
                if self.preflop.max_flop_players < 2 || self.preflop.max_allin_players < 2 {
                    return Err("max_flop_players and max_allin_players must be at least 2".into());
                }
            }
            (None, Some(spot)) => {
                let n = spot.stacks.len();
                if !(2..=MAX_PLAYERS).contains(&n) {
                    return Err(format!("[spot] needs 2 to {MAX_PLAYERS} stacks, found {n}"));
                }
                if spot.ranges.len() != n {
                    return Err(format!("[spot] has {n} stacks but {} ranges", spot.ranges.len()));
                }
                if !spot.names.is_empty() && spot.names.len() != n {
                    return Err(format!("[spot] has {n} stacks but {} names", spot.names.len()));
                }
                if let Some(name) = spot.names.iter().enumerate().find_map(|(i, a)| spot.names[..i].contains(a).then_some(a)) {
                    return Err(format!("[spot] has two players called '{name}'"));
                }
                let left: Vec<f64> = spot.stacks.iter().copied().filter(|&s| s != 0.0).collect();
                positive("stacks", &left)?;
                if left.len() < 2 {
                    return Err("[spot] at least two players need chips to bet with".into());
                }
                if left.len() < n && self.icm.is_some() {
                    return Err("[spot] with ICM, nobody can be all-in already".into());
                }
                positive("the pot", &[spot.pot])?;
                positive("the big blind", &[spot.big_blind])?;
                countable(spot.stacks.iter().sum::<f64>() + spot.pot, "big_blind")?;
                let board = crate::cards::parse_cards(&spot.board)?;
                if !(3..=5).contains(&board.len()) {
                    return Err(format!("the board needs 3 to 5 cards, found {}", board.len()));
                }
            }
            _ => return Err("the configuration needs exactly one of [game] and [spot]".into()),
        }
        if let Some(rake) = &self.rake
            && !((0.0..100.0).contains(&rake.percent) && rake.cap >= 0.0)
        {
            return Err("rake percent must be in 0..100 and the cap non-negative".into());
        }
        if self.rake.is_some() && self.icm.is_some() {
            return Err("rake and ICM cannot be combined".into());
        }
        if let Some(icm) = &self.icm {
            let n = self.game.as_ref().map_or_else(|| self.spot.as_ref().unwrap().stacks.len(), |g| g.stacks.len());
            if !icm.bounties.is_empty() && icm.bounties.len() != n {
                return Err(format!("[icm] has {} bounties for {n} players", icm.bounties.len()));
            }
            if icm.bounties.iter().any(|b| !b.is_finite() || *b < 0.0) {
                return Err("bounties cannot be negative".into());
            }
        }
        for (name, t) in
            [("preflop", self.preflop.allin_threshold), ("postflop", self.postflop.allin_threshold)]
        {
            if t.is_nan() || t <= 0.0 {
                return Err(format!("{name}.allin_threshold must be positive"));
            }
        }
        let counts = [self.abstraction.flop, self.abstraction.turn, self.abstraction.river];
        for count in counts.into_iter().flatten() {
            if count == 0 && self.game.is_some() {
                return Err("a preflop solve needs a bucket count for every street".into());
            }
            if count == 1 || count >= u16::MAX as usize {
                return Err("the number of buckets must be between 2 and 65534".into());
            }
        }
        let s = &self.solve;
        if !(s.target >= 0.0 && s.sampling_target >= 0.0 && s.time >= 0.0 && s.checkpoint >= 0.0 && s.max_memory >= 0.0) {
            return Err("[solve] targets, time, checkpoint and max_memory cannot be negative".into());
        }
        Ok(())
    }

    /// Size of the big blind in the units used by the file.
    pub fn big_blind(&self) -> f64 {
        match (&self.game, &self.spot) {
            (Some(g), _) => g.blinds[1],
            (_, Some(s)) => s.big_blind,
            _ => 1.0,
        }
    }

    /// Converts an amount from file units to internal chips.
    pub fn to_units(&self, amount: f64) -> i32 {
        (amount / self.big_blind() * UNITS_PER_BB).round() as i32
    }
}

/// Position names in preflop acting order.
pub fn position_names(num_players: usize) -> Vec<&'static str> {
    const NAMES: [&str; 9] = ["UTG", "UTG1", "UTG2", "LJ", "HJ", "CO", "BTN", "SB", "BB"];
    match num_players {
        2 => vec!["SB", "BB"],
        // UTG is the name of the first seat from six players up.
        6 => vec!["UTG", "HJ", "CO", "BTN", "SB", "BB"],
        7 => vec!["UTG", "LJ", "HJ", "CO", "BTN", "SB", "BB"],
        8 => vec!["UTG", "UTG1", "LJ", "HJ", "CO", "BTN", "SB", "BB"],
        n => NAMES[9 - n..].to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_round_trip() {
        for s in ["75%", "3x+1x", "2.5bb+1bb", "geo", "geo2", "allin", "33.3%"] {
            assert_eq!(Size::parse(s).unwrap().to_string(), s);
        }
        for s in ["", "75", "x", "-3x", "geo9", "3x+1bb", "abc"] {
            assert!(Size::parse(s).is_err(), "{s}");
        }
    }

    #[test]
    fn minimal_config_and_round_trip() {
        let c = Config::from_toml("[game]\nstacks = [100, 100, 100]\n[postflop.multiway]\nbet = \"50%\"").unwrap();
        let again = Config::from_toml(&c.to_toml()).unwrap();
        assert_eq!(c.to_toml(), again.to_toml());
        assert_eq!(c.to_units(2.5), 2500);
    }

    #[test]
    fn written_files_keep_every_setting() {
        let texts = [
            "[game]\nstacks = [100, 40, 100]\nante = 0.1\n[preflop]\nonly = true\nlimp = \"all\"\nopen_by_position = { SB = \"3bb\" }\n\
             [postflop.turn]\ndonk = []\nbet = \"geo\"\n[abstraction]\nriver = 99\n[rake]\npercent = 5\n[solve]\ncompress = true",
            "[spot]\nboard = \"As Kd 7h\"\npot = 5\nstacks = [10, 10]\nranges = [\"AA\", \"KK\"]\nnames = [\"A\", \"B\"]\n\
             [icm]\npayouts = [3, 2, 1]\nfield = [[10, 20]]\nbounties = [1, 2]\n[postflop.multiway]\nmax_raises = 0",
        ];
        for text in texts {
            let c = Config::from_toml(text).unwrap();
            let again = Config::from_toml(&c.to_toml()).unwrap();
            assert_eq!(serde_json::to_string(&c).unwrap(), serde_json::to_string(&again).unwrap(), "{}", c.to_toml());
        }
    }

    #[test]
    fn bucket_defaults_depend_on_the_start() {
        let a = AbstractionConfig { river: Some(100), ..Default::default() };
        assert_eq!((a.counts(0), a.counts(1), a.counts(3)), ([1024, 512, 100], [0, 512, 100], [0, 0, 0]));
    }

    #[test]
    fn examples_are_sound() {
        for (name, text) in EXAMPLES {
            assert!(Config::from_toml(text).is_ok(), "{name}");
            assert!(text.starts_with("# "), "{name} says what it is");
        }
    }

    #[test]
    fn mistakes_are_rejected() {
        for bad in [
            "",
            "[game]\nstacks = [100]",
            "[game]\nstacks = [100, 100]\nblind = 3",
            "[spot]\nboard = \"AsKs\"\npot = 5\nstacks = [10, 10]\nranges = [\"AA\", \"KK\"]",
            "[spot]\nboard = \"AsKsQs\"\npot = 5\nstacks = [10, 10]\nranges = [\"AA\"]",
            "[game]\nstacks = [100, 100]\n[preflop]\nopen_by_position = { XX = [\"3bb\"] }",
            "[game]\nstacks = [100, 100]\n[abstraction]\nriver = 0",
            "[game]\nstacks = [100, 100]\n[icm]\npayouts = [2, 1]\nbounties = [1]",
            "[spot]\nboard = \"AsKsQs\"\npot = 5\nstacks = [10, 10]\nranges = [\"AA\", \"KK\"]\nnames = [\"BB\", \"BB\"]",
            "[game]\nstacks = [100, 100]\nante = nan",
            "[game]\nstacks = [100, 100]\nbb_ante = inf",
            "[game]\nstacks = [100, 100]\nblinds = [nan, 1]",
        ] {
            assert!(Config::from_toml(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn chips_need_a_big_blind_in_chips() {
        let game = |blinds: &str| Config::from_toml(&format!("[game]\nstacks = [600000, 500000]\n{blinds}")).map(|_| ());
        assert!(game("").unwrap_err().contains("`blinds`"));
        game("blinds = [10000, 20000]").unwrap();
        let spot = |more: &str| {
            let cards = "board = \"AsKsQs\"\nranges = [\"AA\", \"KK\"]";
            Config::from_toml(&format!("[spot]\n{cards}\nstacks = [400000, 400000]\npot = 300000\n{more}")).map(|_| ())
        };
        assert!(spot("").unwrap_err().contains("`big_blind`"));
        spot("big_blind = 20000").unwrap();
    }
}
