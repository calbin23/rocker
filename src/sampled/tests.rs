//! The sampling engine against the exact engine and against known solutions.

use super::*;
use crate::betting::Rules;
use crate::cards::{NUM_COMBOS, parse_cards};
use crate::config::Config;
use crate::range::Range;

/// A solver for a postflop spot in which every hand on every runout is kept apart.
pub fn lossless(toml: &str, options: Options) -> Solver {
    let config = Config::from_toml(toml).unwrap();
    let spot = config.spot.clone().unwrap();
    let rules = Rules::new(&config).unwrap();
    let tree = Arc::new(Tree::build(&rules, 1 << 20).unwrap());
    let payoffs = Payoffs::new(&rules).unwrap();
    let board = parse_cards(&spot.board).unwrap();
    let ranges: Vec<Box<[f32; NUM_COMBOS]>> = spot.ranges.iter().map(|r| Range::parse(r).unwrap().weights).collect();
    let groupings = std::array::from_fn(|_| Grouping::Hands { known: board.len() });
    let cards = CardModel::new(spot.stacks.len(), board, ranges, groupings).unwrap();
    Solver::new(tree, payoffs, cards, options).unwrap()
}

/// Exact expected values and exploitability (in payoff units) of a heads-up solution.
pub fn judge(s: &Solver) -> crate::exact::Evaluation {
    let ranges = [0, 1].map(|p| &*s.cards.ranges[p]);
    let mut exact = crate::exact::FullSolver::new(s.tree.clone(), &s.payoffs, &s.cards.board, ranges, 0).unwrap();
    exact.set_strategy(&|node, board, combos, out| s.strategy(node, board, combos, out));
    exact.evaluate()
}

const RIVER_SPOT: &str = "[spot]\nboard = \"KsQd7h4c2s\"\npot = 4\nstacks = [9, 9]\n\
    ranges = [\"AA,KQ,87s,A5s:0.5,77\", \"KK,AQ,JTs,99:0.25,K7s\"]\n\
    [postflop]\nbet = [\"50%\", \"100%\"]\nallin_spr = 3";

#[test]
fn approaches_equilibrium_on_a_river() {
    let mut s = lossless(RIVER_SPOT, Options::default());
    let mut last = f64::MAX;
    for deals in [20_000, 180_000] {
        s.run(deals, &|| false);
        let e = judge(&s);
        println!("{} deals: {e:?} exploitability {:.3}% of pot", s.deals(), e.exploitability() / 4.0 * 100.0);
        assert!(e.exploitability() < last * 0.6);
        last = e.exploitability();
    }
    assert!(last / 4.0 < 0.01);
}

/// A solver for a hand from preflop on. Later streets keep hands apart, which is only
/// feasible (memory is committed when touched) if few of them are played.
pub fn from_preflop(toml: &str, options: Options) -> Solver {
    let config = Config::from_toml(toml).unwrap();
    let rules = Rules::new(&config).unwrap();
    let tree = Arc::new(Tree::build(&rules, 1 << 20).unwrap());
    let payoffs = Payoffs::new(&rules).unwrap();
    let n = rules.num_players;
    let ranges = (0..n).map(|_| Range::full().weights).collect();
    let groupings = std::array::from_fn(|s| if s == 0 { Grouping::Classes } else { Grouping::Hands { known: s + 2 } });
    let cards = CardModel::new(n, Vec::new(), ranges, groupings).unwrap();
    Solver::new(tree, payoffs, cards, options).unwrap()
}

/// One combo of every starting-hand class.
fn representatives() -> Vec<u16> {
    (0..169).map(|k| (0..NUM_COMBOS as u16).find(|&c| crate::cards::COMBO_CLASS[c as usize] == k).unwrap()).collect()
}

/// Heads-up shove-or-fold with 10 big blinds, judged by exact equities over all boards.
#[test]
fn heads_up_push_fold() {
    let toml = "[game]\nstacks = [10, 10]\n[preflop]\nopen = \"allin\"\nlimp = \"none\"";
    let mut s = from_preflop(toml, Options::default());
    assert_eq!(s.tree.num_decisions, 2);
    let learned = s.run(400_000, &|| false);
    let hands = representatives();
    let bb = s.tree.nodes[0].children().find(|&c| s.tree.nodes[c].kind == NodeKind::Decision).unwrap();
    // The aggressive action comes last at both nodes.
    let last = |node: usize| -> Vec<f64> {
        let mut out = vec![0.0; 2 * 169];
        s.strategy(node, &[], &hands, &mut out);
        out[169..].iter().map(|&p| p as f64).collect()
    };
    let (shove, call) = (last(0), last(bb));

    let m = crate::equity::PreflopMatrix::new();
    let pairs = 1326.0 * 1225.0;
    // Small blind: fold -0.5, uncalled shove +1, called 20 * equity - 10.
    let called = |a: usize, b: usize| 20.0 * m.equity(a as u8, b as u8) - 10.0;
    let (mut sb_ev, mut sb_best, mut bb_ev, mut bb_best) = (0.0, 0.0, 0.0, 0.0);
    for a in 0..169 {
        let value: f64 = (0..169).map(|b| m.pairs(a as u8, b as u8) * (call[b] * called(a, b) + (1.0 - call[b]))).sum();
        let fold: f64 = (0..169).map(|b| m.pairs(a as u8, b as u8) * -0.5).sum();
        sb_ev += (shove[a] * value + (1.0 - shove[a]) * fold) / pairs;
        sb_best += value.max(fold) / pairs;
    }
    for b in 0..169 {
        let sum = |f: &dyn Fn(usize) -> f64| (0..169).map(|a| m.pairs(a as u8, b as u8) * f(a)).sum::<f64>();
        let walk = sum(&|a| (1.0 - shove[a]) * 0.5);
        let (value, fold) = (sum(&|a| -shove[a] * called(a, b)), sum(&|a| -shove[a]));
        bb_ev += (walk + call[b] * value + (1.0 - call[b]) * fold) / pairs;
        bb_best += (walk + value.max(fold)) / pairs;
    }
    let exploitability = (sb_best - sb_ev + bb_best - bb_ev) / 2.0;
    println!("exploitability {:.5} bb, SB {sb_ev:.4} bb, learned {learned:?}", exploitability);
    assert!((sb_ev + bb_ev).abs() < 1e-9);
    assert!(exploitability < 0.002, "{exploitability} bb");
    let combos = |v: &[f64]| (0..169).map(|k| v[k] * crate::cards::class_combos(k as u8) as f64).sum::<f64>() / 13.26;
    println!("shove {:.1}%, call {:.1}%", combos(&shove), combos(&call));
    assert!((combos(&shove) - 58.3).abs() < 1.0 && (combos(&call) - 37.4).abs() < 1.0);
    let sampled = s.evaluate(200_000, 7, &|| false);
    assert!((sampled[0].mean - sb_ev).abs() < 5.0 * sampled[0].error + 1e-3, "{sampled:?} vs {sb_ev}");
}

/// Plays the average strategies hand by hand, with none of the engine's shortcuts.
fn simulate(s: &Solver, hands: u64) -> Vec<Estimate> {
    use rayon::prelude::*;
    let parts: Vec<Moments> = (0..64u64)
        .into_par_iter()
        .map(|part| {
            let mut rng = Rng::new(99, part);
            let mut deal = deal::Deal::new(1);
            let mut moments = Moments::default();
            for _ in 0..hands / 64 {
                s.cards.deal(&mut rng, &mut deal);
                let mut node = 0;
                while s.tree.nodes[node].kind == NodeKind::Decision {
                    let at = &s.tree.nodes[node];
                    let mut p = vec![0.0; at.num_actions as usize];
                    let hand = deal.hands[at.player as usize];
                    s.strategy(node, deal.board(at.street), &[hand], &mut p);
                    s.slips(node, deal.board(at.street))(hand as usize, &mut p);
                    let mut u = rng.uniform();
                    let choice = p.iter().position(|&p| {
                        u -= p;
                        u < 0.0
                    });
                    node = at.first_child as usize + choice.unwrap_or_else(|| p.iter().rposition(|&p| p > 0.0).unwrap());
                }
                let board = crate::eval::evaluator().board(deal.runs[0].board);
                let strength = deal.hands.map(|h| {
                    let [a, b] = crate::cards::COMBOS[h as usize].map(Card);
                    if deal.runs[0].mask & (a.mask() | b.mask()) == 0 { board.rank(a, b) } else { 0 }
                });
                let terminal = &s.tree.terminals[s.tree.nodes[node].index as usize];
                moments.add(&s.payoffs.settle(terminal, &strength));
            }
            moments
        })
        .collect();
    parts.into_iter().fold(Moments::default(), Moments::merge).estimates(s.cards.num_players)
}

fn check_against_simulation(toml: &str) {
    let mut s = from_preflop(toml, Options::default());
    s.run(20_000, &|| false);
    let (walked, played) = (s.evaluate(60_000, 3, &|| false), simulate(&s, 1_500_000));
    println!("{} nodes\n  walked {walked:?}\n  played {played:?}", s.tree.nodes.len());
    let total: f64 = walked.iter().map(|e| e.mean).sum();
    let error = walked.iter().map(|e| e.error).sum::<f64>();
    if s.payoffs.is_linear() && s.tree.rules.config.rake.is_none() {
        assert!(total.abs() < 5.0 * error, "payoffs add up to {total}");
    }
    for (a, b) in walked.iter().zip(&played) {
        assert!((a.mean - b.mean).abs() <= 4.5 * (a.error.powi(2) + b.error.powi(2)).sqrt(), "{a:?} vs {b:?}");
    }
}

#[test]
fn three_players_with_side_pots_match_simulation() {
    check_against_simulation(
        "[game]\nstacks = [8, 5, 14]\nante = 0.125\n[preflop]\nopen = [\"2.5bb\", \"allin\"]\nlimp = \"all\"\n\
         [postflop]\nbet = \"75%\"\nmax_raises = 1\n",
    );
}

#[test]
fn four_players_with_prizes_match_simulation() {
    check_against_simulation(
        "[game]\nstacks = [7, 4, 9, 6]\nbb_ante = 1\n[icm]\npayouts = [50, 30, 20]\nothers = [5]\n[preflop]\nopen = [\"2bb\", \"allin\"]\n\
         3bet = \"allin\"\n3bet_oop = \"allin\"\nmax_flop_players = 3\n[postflop]\nbet = \"100%\"\nmax_raises = 0\n",
    );
}

#[test]
fn nine_players_match_simulation() {
    check_against_simulation(
        "[game]\nstacks = [6, 9, 12, 7, 8, 4, 5, 11, 10]\nante = 0.125\n[preflop]\nopen = \"allin\"\nlimp = \"none\"\n",
    );
}

#[test]
fn raked_heads_up_play_matches_simulation() {
    check_against_simulation(
        "[game]\nstacks = [12, 12]\n[rake]\npercent = 5\ncap = 0.5\n[preflop]\nopen = \"2.5bb\"\nlimp = \"all\"\n",
    );
}

#[test]
fn a_missing_small_blind_matches_simulation() {
    check_against_simulation(
        "[game]\nstacks = [8, 5, 1, 14]\nante = 0.125\nempty = [\"SB\"]\n[preflop]\nopen = [\"2.5bb\", \"allin\"]\nlimp = \"all\"\n\
         [postflop]\nbet = \"75%\"\nmax_raises = 1\n",
    );
}

#[test]
fn players_without_chips_match_simulation() {
    let toml = "[spot]\nboard = \"KsQd7h4c\"\npot = 6\nstacks = [9, 0, 9]\nranges = [\"AA,KQ,87s\", \"KK,AQ,JTs\", \"99,A5s,K7s\"]\n\
        [postflop]\nbet = [\"100%\"]\nmax_raises = 1";
    let mut s = lossless(toml, Options::default());
    s.run(20_000, &|| false);
    for (a, b) in s.evaluate(60_000, 3, &|| false).iter().zip(&simulate(&s, 1_000_000)) {
        println!("walked {a:?} played {b:?}");
        assert!((a.mean - b.mean).abs() < 4.5 * a.error.hypot(b.error), "{a:?} vs {b:?}");
    }
}

/// Three players who limp, a small raise and a bet of a size of its own.
const PLAYED: &str = "[game]\nstacks = [8, 5, 14]\nante = 0.125\n[preflop]\nopen = [\"2.5bb\", \"allin\"]\nlimp = \"none\"\n\
    max_flop_players = 2\n[postflop]\nbet = \"75%\"\nmax_raises = 1\n[played]\nline = \"c c r2 c c / x b1.3 f c / x x / b3 c\"\nplayer = \"SB\"\n";

#[test]
fn played_lines_match_simulation() {
    check_against_simulation(PLAYED);
}

#[test]
fn played_lines_with_prizes_match_simulation() {
    check_against_simulation(
        "[game]\nstacks = [7, 4, 9, 6]\n[icm]\npayouts = [50, 30, 20]\nothers = [5]\n[preflop]\nopen = [\"2bb\", \"allin\"]\n\
         3bet = \"allin\"\n3bet_oop = \"allin\"\nmax_flop_players = 2\n[postflop]\nbet = \"100%\"\nmax_raises = 0\n\
         [played]\nline = \"c f c x / x b1 c f\"\nplayer = \"SB\"\n",
    );
}

/// Following the line more often than the strategies do must not change what anything is worth.
#[test]
fn steering_changes_no_values() {
    let mut s = from_preflop(PLAYED, Options::default());
    s.run(20_000, &|| false);
    let scratch = Table::zeroed(s.regrets.len(), true).unwrap();
    let average = s.average();
    let mut means = Vec::new();
    for learn in [None, Some(&scratch)] {
        let task = Task { hero: average, others: average, learn, average: None, weights: [1.0, 0.0] };
        let (_, parts) = s.for_deals(0..150_000, 5, &s.cards, task, &|| false, Moments::default, |walker, _, m| {
            let mut values = [0.0; MAX_PLAYERS];
            (0..3).for_each(|p| values[p] = walker.traverse(p));
            m.add(&values);
        });
        means.push(parts.into_iter().fold(Moments::default(), Moments::merge).estimates(3));
    }
    println!("plain {:?}\nsteered {:?}", means[0], means[1]);
    for (a, b) in means[0].iter().zip(&means[1]) {
        assert!((a.mean - b.mean).abs() < 4.5 * a.error.hypot(b.error), "{a:?} vs {b:?}");
    }
}

/// Nobody goes all-in with 40 big blinds in equilibrium. Those who do it still have something.
#[test]
fn absurd_steps_get_plausible_hands() {
    let toml = "[game]\nstacks = [40, 40]\n[preflop]\nonly = true\nlimp = \"none\"\nopen = \"2.5bb\"\n3bet = \"allin\"\n3bet_oop = \"allin\"\n\
        allin_below = 0\n[played]\nline = \"a c\"\nplayer = \"BB\"\n";
    let mut s = from_preflop(toml, Options::default());
    for _ in 0..6 {
        s.run(60_000, &|| false);
    }
    let (shove, call) = (s.tree.line[0].1 as usize, s.line.step(1).taken);
    let of = |name: &str| {
        let range = Range::parse(name).unwrap();
        (0..NUM_COMBOS).find(|&c| range.weights[c] > 0.0).unwrap()
    };
    let behind = s.reach(shove, &[]);
    let holds = |name: &str| behind[0][of(name)] / behind[0].iter().copied().fold(0.0, f32::max);
    println!("shoves: 88 {:.3} AKo {:.3} A9s {:.3} KTs {:.3} 72o {:.4} 83o {:.4}", holds("88"), holds("AKo"), holds("A9s"), holds("KTs"), holds("72o"), holds("83o"));
    assert!(holds("AKo") > 0.3 && holds("88") > 0.1 && holds("72o") < 0.01 && holds("83o") < 0.01);
    let calls = |name: &str| {
        let mut out = vec![0.0; 2];
        s.strategy(shove, &[], &[of(name) as u16], &mut out);
        out[call]
    };
    println!("calls: AA {} AKs {} TT {} K9o {} 72o {}", calls("AA"), calls("AKs"), calls("TT"), calls("K9o"), calls("72o"));
    assert!(calls("AA") > 0.95 && calls("AKs") > 0.95 && calls("TT") > 0.9 && calls("K9o") < 0.1 && calls("72o") < 0.02);
}

const TURN_SPOT: &str = "[spot]\nboard = \"KsQd7h4c\"\npot = 4\nstacks = [9, 9]\n\
    ranges = [\"AA,KQ,87s,A5s:0.5,77\", \"KK,AQ,JTs,99:0.25,K7s\"]\n\
    [postflop]\nbet = [\"50%\", \"100%\"]\nallin_spr = 3";

#[test]
fn hand_values_match_the_exact_engine() {
    let mut s = lossless(TURN_SPOT, Options::default());
    s.run(30_000, &|| false);
    let ranges = [0, 1].map(|p| &*s.cards.ranges[p]);
    let mut exact = crate::exact::FullSolver::new(s.tree.clone(), &s.payoffs, &s.cards.board, ranges, 0).unwrap();
    exact.set_strategy(&|node, board, combos, out| s.strategy(node, board, combos, out));
    // The root, a later decision on the turn, and one on the river.
    let decision = |mut id: usize, path: &[usize]| {
        path.iter().for_each(|&a| id = s.tree.nodes[id].children().nth(a).unwrap());
        assert_eq!(s.tree.nodes[id].kind, NodeKind::Decision);
        id
    };
    for (node, runout) in [(0, ""), (decision(0, &[1]), ""), (decision(0, &[0, 0]), "2s"), (decision(0, &[1, 1, 0]), "Qh")] {
        let runout = parse_cards(runout).unwrap();
        let board = [&s.cards.board[..], &runout].concat();
        let view = exact.view(node, &runout).unwrap();
        let reach = s.reach(node, &board);
        let hero = view.player;
        let values = s.values(node, &board, hero, 40_000, &|| false).unwrap();
        let other = s.values(node, &board, 1 - hero, 40_000, &|| false).unwrap();
        let (mut worst, mut checked) = (0.0f32, 0);
        for c in 0..NUM_COMBOS {
            for p in 0..2 {
                assert!((reach[p][c] - view.reach[p][c]).abs() < 1e-5);
            }
            if view.reach[hero][c] == 0.0 {
                continue;
            }
            for a in 0..view.strategy.len() {
                let sigma = (values.mean[a][c] - view.action_ev[a][c]).abs() / (values.error[a][c] + 2e-3);
                worst = worst.max(sigma);
                checked += 1;
            }
        }
        for c in (0..NUM_COMBOS).filter(|&c| view.reach[1 - hero][c] > 0.0) {
            worst = worst.max((other.mean[0][c] - view.ev[1 - hero][c]).abs() / (other.error[0][c] + 2e-3));
            checked += 1;
        }
        println!("{}: {checked} values, largest deviation {worst:.2} standard errors", s.tree.describe_line(node));
        assert!(checked > 20 && worst < 5.5);
    }
}

#[test]
fn best_responses_match_the_exact_engine() {
    let mut s = lossless(TURN_SPOT, Options::default());
    s.run(20_000, &|| false);
    let exact = judge(&s);
    let mut responses = s.responses().unwrap();
    for hero in 0..2 {
        s.train(&mut responses, hero, 150_000, &|| false);
        let d = s.test(&responses, hero, &|d| d.deals >= 100_000, &|| false);
        let gain = exact.best_response[hero] - exact.ev[hero];
        println!("player {hero}: {d:?}, exact ev {:.4} gain {gain:.4}", exact.ev[hero]);
        assert!((d.ev.mean - exact.ev[hero]).abs() < 5.0 * d.ev.error);
        assert!(d.gain.mean < gain + 4.0 * d.gain.error && d.gain.mean > 0.75 * gain);
    }
}

/// Stops at a target, and is about as good as that by the judgement of the exact engine.
#[test]
fn targets_are_reached() {
    use crate::accuracy::{Checker, advance};
    use crate::solve::{Finish, Solution, Solver as Engine};
    use std::time::Duration;
    let spot = "[spot]\nboard = \"KsQd7h4c\"\npot = 4\nstacks = [9, 9]\nranges = [\"AA,KQ,87s,A5s\", \"KK,AQ,JTs,99,K7s\"]\n\
        [abstraction]\nriver = 0\n[solve]\nengine = \"sampling\"\n";
    let solve = |s: &mut Solution| {
        let mut checker = Checker::new(s).unwrap();
        loop {
            if let Some(finish) = advance(s, &mut checker, Duration::from_millis(300), &|| false) {
                return finish;
            }
        }
    };
    let truth = |s: &Solution| match &s.solver {
        Engine::Sampling(e) => judge(e).exploitability() / 4.0 * 100.0,
        _ => unreachable!(),
    };
    let mut s = Solution::new(&Config::from_toml(&format!("{spot}sampling_target = 3\n")).unwrap(), &|_| {}).unwrap();
    assert_eq!((s.limits.target, s.limits.seconds), (3.0, f64::INFINITY));
    assert_eq!(solve(&mut s), Finish::Target);
    let found = s.history.last().unwrap().exploitability.unwrap();
    println!("found {found:.2}%, really {:.2}% after {} deals", truth(&s), s.steps());
    assert!(found <= 3.0 && truth(&s) < 2.0 * 3.0 && truth(&s) > 0.7 * found);
    assert_eq!(s.gains.as_ref().unwrap().steps, s.steps());

    // Going on without anything else heads for the same target, and is there already.
    let steps = s.steps();
    s.go_on(None, None, None);
    assert!(s.reached() == Some(Finish::Target) && Checker::new(&s).unwrap().is_none());
    let better = found * 0.7;
    s.go_on(None, Some(better), None);
    assert!(s.expected_end().unwrap() > s.seconds);
    assert_eq!(solve(&mut s), Finish::Target);
    println!("then really {:.2}% after {} deals", truth(&s), s.steps());
    assert!(s.steps() > steps && truth(&s) < 2.0 * better);

    // More time is more time, however good it is.
    let seconds = s.seconds;
    s.go_on(Some(0.5), None, None);
    assert!(s.limits.target == 0.0 && Checker::new(&s).unwrap().is_none());
    assert!(solve(&mut s) == Finish::Time && s.seconds >= seconds + 0.5);
}
