//! The command line.

/// Like `println!`, but nothing happens if nobody is reading any more: a solve should not be lost
/// because its output was piped to `head`.
macro_rules! say {
    ($($text:tt)*) => {
        $crate::cli::write(format_args!($($text)*), "\n")
    };
}

/// The same without starting a new line.
macro_rules! put {
    ($($text:tt)*) => {
        $crate::cli::write(format_args!($($text)*), "")
    };
}

mod show;
mod solve;

use clap::{Args, Parser, Subcommand};
use roker::cards::{Card, NUM_COMBOS, parse_cards};
use roker::config::Config;
use roker::range::Range;
use roker::solve::Solution;
use roker::store::Header;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

#[derive(Parser)]
#[command(version, about = "GTO solver for no-limit hold'em: 2 to 9 players, preflop to river, chip EV or ICM")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Solve a configuration file, or go on with a stored solve (Ctrl-C stops and saves)
    Solve(solve::Options),
    /// Show strategy and values at any point of a stored solve
    View(View),
    /// Measure what each player could gain by deviating from a stored solve
    Verify {
        file: PathBuf,
        /// Time to train the deviations of all players, e.g. 30s or 5m
        #[arg(long, default_value = "60s", value_parser = duration)]
        time: Duration,
        #[arg(long)]
        threads: Option<usize>,
    },
    /// Show what a stored solve contains
    Info { file: PathBuf },
    /// Say how large a solve would be without starting it
    Estimate { config: PathBuf },
    /// Turn a point of a stored solve into a configuration of its own, to refine it
    Spot {
        file: PathBuf,
        #[command(flatten)]
        at: At,
        /// Where to write the configuration; it is printed otherwise
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Keep only the strategies of a stored solve: much smaller, but it cannot be resumed
    Compact {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Print an example configuration
    Example {
        /// One of: heads-up, six-max, nine-max, push-fold, icm, flop, multiway
        #[arg(default_value = "heads-up")]
        name: String,
    },
    /// Prize equity of tournament stacks
    Icm {
        /// Prizes from first place down, e.g. 50,30,20
        #[arg(long, value_delimiter = ',', required = true)]
        payouts: Vec<f64>,
        /// Stacks at the table (2 to 9 players)
        #[arg(long, value_delimiter = ',', required = true)]
        stacks: Vec<f64>,
        /// Stacks of everybody else in the tournament
        #[arg(long, value_delimiter = ',')]
        others: Vec<f64>,
    },
    /// All-in equity of ranges, e.g. `roker equity AA "KK,AKs" --board Ks7h2d`
    Equity {
        #[arg(required = true, num_args = 2..=9)]
        ranges: Vec<String>,
        #[arg(long, default_value = "")]
        board: String,
        /// Random deals where the possibilities are too many to count
        #[arg(long, default_value_t = 4_000_000)]
        samples: u64,
    },
}

/// A point in the betting tree.
#[derive(Args)]
struct At {
    /// Actions so far, e.g. "r2.5 c x b50%": f (fold), x (check), c (call), a (all-in), b or r
    /// (bet or raise) with the total bet in big blinds or as a share of the pot
    #[arg(default_value = "", allow_hyphen_values = true)]
    line: String,
    /// Cards on the table, e.g. "Ks7h2d" (for a spot, cards after its own board are enough)
    #[arg(long, default_value = "")]
    board: String,
}

#[derive(Args)]
struct View {
    file: PathBuf,
    #[command(flatten)]
    at: At,
    /// Show every combination of a hand, e.g. AKs or AhKh
    #[arg(long)]
    hand: Option<String>,
    /// Compare the strategy on all cards that could come last
    #[arg(long)]
    runouts: bool,
    /// Compare the strategy on all flops
    #[arg(long, conflicts_with = "runouts")]
    flops: bool,
    /// Time to estimate values with the sampling engine
    #[arg(long, default_value = "2s", value_parser = duration)]
    time: Duration,
    /// Print everything as JSON
    #[arg(long)]
    json: bool,
}

/// Reads `90`, `90s`, `10m` or `1.5h`.
fn duration(text: &str) -> Result<Duration, String> {
    let (number, unit) = match text.trim().char_indices().find(|(_, c)| c.is_ascii_alphabetic()) {
        Some((i, _)) => text.trim().split_at(i),
        None => (text.trim(), "s"),
    };
    let scale = match unit {
        "s" | "sec" => 1.0,
        "m" | "min" => 60.0,
        "h" => 3600.0,
        _ => return Err("use seconds (90s), minutes (10m) or hours (1.5h)".into()),
    };
    let value: f64 = number.trim().parse().map_err(|_| format!("'{text}' is not a duration"))?;
    Duration::try_from_secs_f64(value * scale).map_err(|e| e.to_string())
}

fn write(text: std::fmt::Arguments, end: &str) {
    let mut out = std::io::stdout().lock();
    let _ = write!(out, "{text}{end}").and_then(|()| out.flush());
}

fn note(message: &str) {
    eprintln!("{message}");
}

fn read_config(path: &Path) -> Result<Config, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    Config::from_toml(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Node and complete board for a line.
fn locate(solution: &Solution, at: &At) -> Result<(usize, Vec<Card>), String> {
    let node = solution.follow(&at.line)?;
    let given = parse_cards(&at.board)?;
    let start = solution.starting_board();
    let whole = given.starts_with(&start);
    let board = if whole { given } else { [&start[..], &given].concat() };
    Ok((node, board))
}

pub fn run() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Solve(options) => solve::run(options),
        Command::View(options) => view(options),
        Command::Verify { file, time, threads } => verify(&file, time, threads),
        Command::Info { file } => Header::read(&file).map(|h| show::header(&h, std::fs::metadata(&file).map_or(0, |m| m.len()))),
        Command::Estimate { config } => read_config(&config).and_then(|c| {
            let forecast = roker::solve::forecast(&c)?;
            say!("{}", Solution::title(&c));
            show::forecast(&forecast);
            Ok(())
        }),
        Command::Spot { file, at, output } => spot(&file, &at, output),
        Command::Compact { file, output } => Solution::load(&file, None, &note).and_then(|s| s.save(&output, true)),
        Command::Example { name } => example(&name),
        Command::Icm { payouts, stacks, others } => icm(&payouts, &stacks, &others),
        Command::Equity { ranges, board, samples } => equity(&ranges, &board, samples),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn view(options: View) -> Result<(), String> {
    let hand = options.hand.as_deref().map(Range::parse).transpose()?;
    let solution = Solution::load(&options.file, None, &note)?;
    let (node, board) = locate(&solution, &options.at)?;
    if options.runouts || options.flops {
        let runouts = if options.flops { solution.flops(node)? } else { solution.runouts(node, &board)? };
        if options.json {
            say!("{}", serde_json::to_string(&runouts).map_err(|e| e.to_string())?);
        } else {
            let first = runouts.first().ok_or("no cards are left")?;
            let known: Vec<Card> = first.cards.iter().map(|c| Card::parse(c)).collect::<Result<_, _>>()?;
            let view = solution.view(node, &if options.flops { known } else { [&board[..solution.cards_at(node) - 1], &known].concat() }, Duration::ZERO)?;
            show::runouts(&view, &runouts);
        }
        return Ok(());
    }
    let view = solution.view(node, &board, options.time)?;
    if options.json {
        say!("{}", serde_json::to_string(&view).map_err(|e| e.to_string())?);
        return Ok(());
    }
    show::view(&view);
    if let Some(hand) = &hand {
        show::hand(&view, hand);
    }
    Ok(())
}

fn verify(file: &Path, time: Duration, threads: Option<usize>) -> Result<(), String> {
    let solution = Solution::load(file, threads, &note)?;
    solve::verify(&solution, time)
}

fn spot(file: &Path, at: &At, output: Option<PathBuf>) -> Result<(), String> {
    let solution = Solution::load(file, None, &note)?;
    let (node, board) = locate(&solution, at)?;
    let config = solution.spot_at(node, &board)?;
    let text = format!("# {}\n{}", solution.tree.describe_line(node), config.to_toml());
    match output {
        Some(path) => std::fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display())),
        None => {
            put!("{text}");
            Ok(())
        }
    }
}

const EXAMPLES: [(&str, &str); 7] = [
    ("heads-up", include_str!("../../examples/heads-up.toml")),
    ("six-max", include_str!("../../examples/six-max.toml")),
    ("nine-max", include_str!("../../examples/nine-max.toml")),
    ("push-fold", include_str!("../../examples/push-fold.toml")),
    ("icm", include_str!("../../examples/icm.toml")),
    ("flop", include_str!("../../examples/flop.toml")),
    ("multiway", include_str!("../../examples/multiway.toml")),
];

fn example(name: &str) -> Result<(), String> {
    match EXAMPLES.iter().find(|(n, _)| *n == name) {
        Some((_, text)) => {
            put!("{text}");
            Ok(())
        }
        None => Err(format!("there is no example '{name}'; choose from {}", EXAMPLES.map(|e| e.0).join(", "))),
    }
}

fn icm(payouts: &[f64], stacks: &[f64], others: &[f64]) -> Result<(), String> {
    if !(2..=roker::betting::MAX_PLAYERS).contains(&stacks.len()) {
        return Err("give the stacks of 2 to 9 players at the table; the rest go into --others".into());
    }
    if stacks.iter().any(|s| !s.is_finite() || *s <= 0.0) {
        return Err("stacks must be positive".into());
    }
    let model = roker::icm::Icm::new(payouts, others, stacks.iter().sum())?;
    let mut equities = vec![0.0; stacks.len()];
    model.equities(stacks, stacks, &mut equities);
    let (chips, prizes) = (stacks.iter().chain(others).sum::<f64>(), payouts.iter().sum::<f64>());
    say!("{:>10} {:>10} {:>12} {:>9}", "stack", "chips", "equity", "of prizes");
    for (s, e) in stacks.iter().zip(&equities) {
        say!("{s:>10} {:>9.2}% {e:>12.4} {:>8.2}%", s / chips * 100.0, e / prizes * 100.0);
    }
    Ok(())
}

fn equity(ranges: &[String], board: &str, samples: u64) -> Result<(), String> {
    let parsed: Vec<Range> = ranges.iter().map(|r| Range::parse(r)).collect::<Result<_, _>>()?;
    let weights: Vec<&[f32; NUM_COMBOS]> = parsed.iter().map(|r| &*r.weights).collect();
    let e = roker::equity::range_equities(&weights, &parse_cards(board)?, samples, 1)?;
    for (i, range) in ranges.iter().enumerate() {
        let error = if e.error[i] > 0.0 { format!(" ± {:.3}", e.error[i] * 100.0) } else { String::new() };
        say!("{:>8.3}%{error}  {range}", e.share[i] * 100.0);
    }
    Ok(())
}
