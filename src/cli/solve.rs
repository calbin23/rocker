//! Running solves from the command line.

use super::{duration, note, read_config, show};
use roker::solve::{Finish, Solution, Solver};
use roker::store::EXTENSION;
use std::io::IsTerminal;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(clap::Args)]
pub struct Options {
    /// A configuration (.toml) to solve or a stored solve (.rkr) to go on with
    file: PathBuf,
    /// Where to store the solve; by default next to the configuration, with the ending .rkr
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Replace an existing file
    #[arg(long)]
    force: bool,
    /// Do not store anything
    #[arg(long, conflicts_with = "output")]
    dry: bool,
    /// Time limit, e.g. 90s, 10m or 1.5h. When going on, this much is added
    #[arg(long, value_parser = duration)]
    time: Option<Duration>,
    /// Stop at this exploitability in percent of the pot (exact engine)
    #[arg(long)]
    target: Option<f64>,
    /// Limit of iterations (exact engine) or deals (sampling engine) in total
    #[arg(long)]
    steps: Option<u64>,
    #[arg(long)]
    threads: Option<usize>,
    /// Keep only the strategies in the end: much smaller, but the solve cannot be resumed
    #[arg(long)]
    compact: bool,
}

pub fn run(options: Options) -> Result<(), String> {
    let resume = options.file.extension().is_some_and(|e| e == EXTENSION);
    let path = match (&options.output, resume) {
        _ if options.dry => None,
        (Some(path), _) => Some(path.clone()),
        (None, true) => Some(options.file.clone()),
        (None, false) => Some(options.file.with_extension(EXTENSION)),
    };
    let same = resume && path.as_ref() == Some(&options.file);
    if let Some(path) = &path
        && path.exists()
        && !same
        && !options.force
    {
        return Err(format!(
            "{0} exists already. Run `roker solve {0}` to go on with it, or use --force to replace it",
            path.display()
        ));
    }

    let mut solution = if resume {
        let s = Solution::load(&options.file, options.threads, &note)?;
        if !s.resumable {
            return Err("only the strategies were kept of this solve, so it cannot go on".into());
        }
        s
    } else {
        let mut config = read_config(&options.file)?;
        if let Some(threads) = options.threads {
            config.solve.threads = threads;
        }
        if let Some(target) = options.target {
            config.solve.target = target;
        }
        Solution::new(&config, &note)?
    };
    if resume {
        // Limits that have been reached would end the solve at once.
        solution.limits.seconds = f64::INFINITY;
        if options.time.is_none() && matches!(solution.solver, Solver::Sampling(_)) {
            solution.limits.seconds = solution.seconds + solution.config.solve.time.max(300.0);
        }
        solution.limits.steps = u64::MAX;
    }
    if let Some(target) = options.target {
        solution.limits.target = target;
    }
    if let Some(steps) = options.steps {
        solution.limits.steps = steps;
    }
    if let Some(time) = options.time {
        solution.limits.seconds = solution.seconds + time.as_secs_f64();
    }

    say!("{}", Solution::title(&solution.config));
    let threads = match &solution.solver {
        Solver::Exact16(s) => s.threads(),
        Solver::Exact32(s) => s.threads(),
        Solver::Sampling(s) => s.threads(),
    };
    say!(
        "{} engine, {} decisions, {} of tables, {threads} threads",
        solution.solver.describe(),
        show::count(solution.tree.num_decisions as u64),
        roker::solve::gib(solution.table_bytes() as u64),
    );

    let stop = Arc::new(AtomicBool::new(false));
    let signal = stop.clone();
    ctrlc::set_handler(move || {
        if signal.swap(true, Ordering::Relaxed) {
            // Asked twice: do not even wait for the current iteration.
            std::process::exit(130);
        }
    })
    .map_err(|e| e.to_string())?;
    let stopped = || stop.load(Ordering::Relaxed);

    let live = std::io::stdout().is_terminal();
    let every = Duration::from_secs_f64(solution.config.solve.checkpoint.min(1e9));
    let mut saved = Instant::now();
    let mut reported = Instant::now();
    let mut shown = 0;
    let finish = loop {
        let finish = solution.advance(Duration::from_secs(1), &stopped);
        if finish.is_some() || stopped() {
            break finish;
        }
        if live {
            put!("\r\x1b[2K{}", show::progress(&solution));
        } else if solution.history.len() != shown && reported.elapsed() > Duration::from_secs(5) {
            say!("{}", show::progress(&solution));
            (shown, reported) = (solution.history.len(), Instant::now());
        }
        if let Some(path) = &path
            && !every.is_zero()
            && saved.elapsed() > every
        {
            solution.save(path, false)?;
            saved = Instant::now();
        }
    };
    solution.check();
    if live {
        put!("\r\x1b[2K");
    }
    say!("{}", show::progress(&solution));
    say!(
        "{}",
        match finish {
            Some(Finish::Target) => "target reached",
            Some(Finish::Steps) => "step limit reached",
            Some(Finish::Time) => "time limit reached",
            None => "stopped",
        }
    );
    show::result(&solution);
    if let Some(path) = &path {
        solution.save(path, options.compact)?;
        let size = std::fs::metadata(path).map_or(0, |m| m.len());
        say!("stored in {} ({})", path.display(), roker::solve::gib(size));
    }
    Ok(())
}

/// Prints how much each player could gain against the strategies of the others.
pub fn verify(solution: &Solution, time: Duration) -> Result<(), String> {
    say!("{}", Solution::title(&solution.config));
    let pot = solution.starting_pot();
    let names = &solution.tree.rules.names;
    let unit = solution.payoffs.unit();
    match &solution.solver {
        Solver::Sampling(s) => {
            if s.payoffs.num_players != names.len() {
                return Err("damaged solve".into());
            }
            say!("training a counter-strategy per player; the true gain can be a little larger\n");
            say!("{:<8} {:>18} {:>22}", "", format!("EV ({unit})"), "gain by deviating");
            let mut total = 0.0;
            for (p, name) in names.iter().enumerate() {
                let start = Instant::now();
                let share = time / names.len() as u32;
                let d = s.best_response(p, u64::MAX, 200_000, &|| start.elapsed() > share)?;
                let percent = if unit == "bb" { format!(" = {:.2}% of the pot", d.gain.mean / pot * 100.0) } else { String::new() };
                say!(
                    "{name:<8} {:>9.4} ± {:.4} {:>11.4} ± {:.4}{percent}",
                    d.ev.mean, d.ev.error, d.gain.mean, d.gain.error
                );
                total += d.gain.mean;
            }
            say!("\nmean gain {:.4} {unit}", total / names.len() as f64);
        }
        exact => {
            let e = match exact {
                Solver::Exact16(s) => s.evaluate(),
                Solver::Exact32(s) => s.evaluate(),
                Solver::Sampling(_) => unreachable!(),
            };
            say!("{:<8} {:>12} {:>20}", "", format!("EV ({unit})"), "best response gains");
            for p in 0..2 {
                say!("{:<8} {:>12.4} {:>20.4}", names[p], e.ev[p], e.best_response[p] - e.ev[p]);
            }
            say!("\nexploitability {:.4} {unit}", e.exploitability());
        }
    }
    Ok(())
}
