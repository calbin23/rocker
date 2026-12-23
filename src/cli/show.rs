//! Printing for people.

use roker::cards::*;
use roker::range::Range;
use roker::review::Judged;
use roker::solve::{Forecast, Progress, Solution, Solver, gib};
use roker::store::Header;
use roker::view::{Kind, Runout, View};
use std::io::IsTerminal;

/// `12.3k`, `4.56M`
pub fn count(n: u64) -> String {
    match n as f64 {
        x if x < 1e4 => n.to_string(),
        x if x < 1e6 => format!("{:.1}k", x / 1e3),
        x if x < 1e9 => format!("{:.2}M", x / 1e6),
        x => format!("{:.2}G", x / 1e9),
    }
}

fn time(seconds: f64) -> String {
    match seconds {
        s if s < 120.0 => format!("{s:.1}s"),
        s if s < 7200.0 => format!("{:.0}m{:02.0}s", (s / 60.0).floor(), s % 60.0),
        s => format!("{:.0}h{:02.0}m", (s / 3600.0).floor(), s % 3600.0 / 60.0),
    }
}

/// One line on how a solve is going.
pub fn progress(s: &Solution) -> String {
    let steps = count(s.steps());
    let time = time(s.seconds);
    let last = s.history.iter().rev().find(|p| p.exploitability.is_some());
    match (&s.solver, last) {
        (Solver::Sampling(_), last) => {
            let known = last.and_then(|p| Some(format!("  exploitability {:.3}% of the pot (after {} deals)", p.exploitability?, count(p.steps))));
            format!("{time:>8}  {steps:>8} deals  {}/s{}", count((s.steps() as f64 / s.seconds.max(1e-3)) as u64), known.unwrap_or_default())
        }
        (_, Some(Progress { exploitability: Some(e), steps: at, .. })) => {
            format!("{time:>8}  iteration {steps:<6} exploitability {e:.3}% of the pot (iteration {at})")
        }
        _ => format!("{time:>8}  iteration {steps}"),
    }
}

/// Expected values at the end of a solve.
pub fn result(s: &Solution) {
    let Some(r) = &s.result else { return };
    let unit = s.payoffs.unit();
    for ((name, ev), error) in s.tree.rules.names.iter().zip(&r.ev).zip(&r.error) {
        let error = if *error > 0.0 { format!(" ± {error:.4}") } else { String::new() };
        say!("  {name:<6} EV {ev:>9.4}{error} {unit}");
    }
}

/// What the decisions of a hand that was played were worth.
pub fn judged(judged: &Judged) {
    for d in &judged.decisions {
        let best = d.options.iter().filter_map(|o| o.ev).fold(f32::MIN, f32::max);
        say!("\n{}, pot {}bb:", roker::betting::STREET_NAMES[d.street as usize], number(d.pot));
        for (i, o) in d.options.iter().enumerate() {
            let cost = o.ev.map_or("unknown".into(), |ev| if ev == best { "best".into() } else { format!("{:.2}bb worse", best - ev) });
            say!("  {} {:<22} {:>5.1}%  {cost}", if i == d.played { "->" } else { "  " }, o.label, o.frequency * 100.0);
        }
    }
}

pub fn forecast(f: &Forecast) {
    say!("{} engine, {} nodes", f.engine, count(f.nodes));
    let streets = roker::betting::STREET_NAMES;
    let decisions: Vec<String> =
        streets.iter().zip(f.decisions).filter(|(_, n)| *n > 0).map(|(s, n)| format!("{s} {}", count(n))).collect();
    say!("decisions: {}", decisions.join(", "));
    let limit = f.limit_bytes.map_or(String::new(), |l| format!(" of {} that may be used", gib(l)));
    say!("tables: {}{limit}{}", gib(f.table_bytes), if f.fits { "" } else { " - TOO LARGE" });
    f.notes.iter().for_each(|note| say!("note: {note}"));
}

pub fn header(h: &Header, size: u64) {
    say!("{}", Solution::title(&h.config));
    say!(
        "{:?} engine, {} {} in {}, {} nodes, {} on disk{}",
        h.kind,
        count(h.steps),
        if h.kind == roker::solve::Kind::Sampling { "deals" } else { "iterations" },
        time(h.seconds),
        count(h.nodes),
        gib(size),
        if h.resumable { "" } else { ", strategies only" }
    );
    if let Some(r) = &h.result {
        if let Some(e) = h.history.iter().rev().find_map(|p| p.exploitability) {
            say!("exploitability {e:.3}% of the pot");
        }
        say!("EV: {}", r.ev.iter().map(|e| format!("{e:.4}")).collect::<Vec<_>>().join(", "));
    }
    h.judged.iter().for_each(judged);
    say!("\n{}", h.config.to_toml());
}

type Color = [f64; 3];

/// Blue for folding, green for passive and red for aggressive actions, darker the larger.
fn colors(view: &View) -> Vec<Color> {
    let raises = view.choices.iter().filter(|c| matches!(c.option.kind, "bet" | "raise" | "allin")).count();
    let mut seen = 0;
    view.choices
        .iter()
        .map(|c| match c.option.kind {
            "fold" => [66.0, 133.0, 196.0],
            "check" | "call" => [88.0, 172.0, 104.0],
            _ => {
                seen += 1;
                let t = seen as f64 / raises as f64;
                [235.0 - 105.0 * t, 88.0 - 62.0 * t, 76.0 - 50.0 * t]
            }
        })
        .collect()
}

fn paint(text: &str, [r, g, b]: Color, on: bool) -> String {
    if on { format!("\x1b[48;2;{r:.0};{g:.0};{b:.0}m\x1b[38;2;255;255;255m{text}\x1b[0m") } else { text.to_string() }
}

/// Mean over the hands of a class, weighted by how often they get here.
fn class_mean(values: &[f32], reach: &[f32], class: usize) -> Option<f64> {
    let (mut sum, mut total) = (0.0, 0.0);
    for c in (0..NUM_COMBOS).filter(|&c| COMBO_CLASS[c] as usize == class) {
        (sum, total) = (sum + values[c] as f64 * reach[c] as f64, total + reach[c] as f64);
    }
    (total > 0.0).then(|| sum / total)
}

fn situation(v: &View) {
    let mut state = vec![format!("pot {}bb", number(v.pot))];
    if !v.board.is_empty() {
        state.insert(0, v.board.join(" "));
    }
    say!("{}", state.join("  "));
    for s in v.seats.iter().filter(|s| !s.folded) {
        let extra = |label: &str, x: Option<f64>, scale: f64, unit: &str| {
            x.map_or(String::new(), |x| format!("  {label} {:.*}{unit}", if scale > 1.0 { 1 } else { 3 }, x * scale))
        };
        say!(
            "  {:<6} {:>8}bb behind {:>7.1} combos{}{}",
            s.name,
            number(s.stack),
            s.combos,
            extra("equity", s.equity, 100.0, "%"),
            extra("EV", s.ev, 1.0, &format!(" {}", v.unit)),
        );
    }
}

/// Without trailing zeros.
fn number(x: f64) -> String {
    let text = format!("{x:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub fn view(v: &View) {
    let color = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    if !v.history.is_empty() {
        let line: Vec<String> =
            v.history.iter().map(|s| format!("{} {}", v.seats[s.player].name, s.options[s.chosen].label)).collect();
        say!("{}", line.join(", "));
    }
    situation(v);
    let Some(p) = v.player else {
        say!("{}", if v.kind == Kind::Folded { "everybody else has folded" } else { "all cards are dealt and the hands compared" });
        return;
    };
    let seat = &v.seats[p];
    say!("\n{} to act:", seat.name);
    let colors = colors(v);
    for (c, &color_of) in v.choices.iter().zip(&colors) {
        let ev = c.ev.map_or(String::new(), |e| format!("  EV {e:>8.3} {}", v.unit));
        say!("  {} {:<22} {:>6.2}%{ev}", paint("  ", color_of, color), c.option.label, c.frequency * 100.0);
    }
    if let Some(e) = v.ev_error {
        say!("  (values of single hands are good to about ± {e:.3} {})", v.unit);
    }
    say!("");
    for hi in (0..13u8).rev() {
        let row: Vec<String> = (0..13u8)
            .rev()
            .map(|lo| {
                let class = if lo <= hi { class_index(hi, lo, lo != hi) } else { class_index(lo, hi, false) } as usize;
                let name = class_name(class as u8);
                let mix: Vec<Option<f64>> = v.choices.iter().map(|c| class_mean(&c.strategy, &seat.reach, class)).collect();
                let Some(mix) = mix.into_iter().collect::<Option<Vec<f64>>>() else { return format!("{name:<4}   . ") };
                let (best, share) = mix.iter().enumerate().fold((0, -1.0), |b, (i, &x)| if x > b.1 { (i, x) } else { b });
                if color {
                    let blend = std::array::from_fn(|k| mix.iter().zip(&colors).map(|(m, c)| m * c[k]).sum());
                    return paint(&format!("{name:<4}{:>3.0} ", share * 100.0), blend, true);
                }
                let letter = v.choices[best].option.kind.chars().next().unwrap().to_ascii_uppercase();
                format!("{name:<4}{letter}{:>2.0} ", (share * 100.0).min(99.0))
            })
            .collect();
        say!("  {}", row.concat());
    }
}

/// Every combination of some hands on its own.
pub fn hand(v: &View, hands: &Range) {
    let Some(p) = v.player else { return };
    let seat = &v.seats[p];
    say!("\n{:<6}{:>7}{:>8}  {}", "hand", "here", "equity", v.choices.iter().map(|c| format!("{:<20}", c.option.label)).collect::<String>());
    for c in (0..NUM_COMBOS).filter(|&c| hands.weights[c] > 0.0 && seat.reach[c] > 0.0) {
        let cells: String = (v.choices.iter())
            .map(|a| {
                let ev = a.hand_ev.get(c).filter(|e| e.is_finite()).map_or(String::new(), |e| format!(" ({e:.2})"));
                format!("{:<20}", format!("{:.1}%{ev}", a.strategy[c] * 100.0))
            })
            .collect();
        let equity = seat.hand_equity.get(c).filter(|e| e.is_finite()).map_or(String::new(), |e| format!("{:.1}%", e * 100.0));
        say!("{:<6}{:>6.1}%{equity:>8}  {cells}", combo_name(c), seat.reach[c] * 100.0);
    }
}

pub fn runouts(v: &View, runouts: &[Runout]) {
    let Some(p) = v.player else { return };
    say!("{} to act", v.seats[p].name);
    let title = |known: bool, title: &str| if known { format!("{title:>9}") } else { String::new() };
    say!(
        "{:<10}{}{}{}",
        "",
        v.choices.iter().map(|c| format!("{:>22}", c.option.label)).collect::<String>(),
        title(runouts.iter().any(|r| r.ev.is_some()), "EV"),
        title(runouts.iter().any(|r| r.equity.is_some()), "equity")
    );
    let line = |name: &str, frequencies: &[f64], ev: Option<f64>, equity: Option<f64>| {
        let cells: String = frequencies.iter().map(|f| format!("{:>21.1}%", f * 100.0)).collect();
        say!(
            "{name:<10}{cells}{}{}",
            ev.map_or(String::new(), |e| format!("{e:>9.3}")),
            equity.map_or(String::new(), |e| format!("{:>8.1}%", e * 100.0))
        );
    };
    let total: f64 = runouts.iter().map(|r| r.weight as f64).sum();
    let mean = |f: &dyn Fn(&Runout) -> f64| runouts.iter().map(|r| f(r) * r.weight as f64).sum::<f64>() / total;
    for r in runouts {
        line(&r.cards.join(""), &r.frequencies, r.ev, r.equity);
    }
    let frequencies: Vec<f64> = (0..v.choices.len()).map(|a| mean(&|r| r.frequencies[a])).collect();
    line("mean", &frequencies, None, None);
}
