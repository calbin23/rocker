//! The optimised engine against a naive reference and against known solutions.

use super::*;
use crate::betting::{MAX_PLAYERS, Rules};
use crate::cards::{COMBO_MASKS, COMBOS, cards_mask, parse_cards};
use crate::config::Config;
use crate::eval::evaluator;
use crate::range::Range;
use crate::simd::{BLOCK, Block};
use crate::tree::NodeKind;
use std::collections::HashMap;

/// Textbook discounted CFR: plain recursion, every pair of hands compared at every
/// terminal, no suit symmetry, no vectorisation, double precision.
struct Reference {
    tree: Arc<Tree>,
    hands: [Vec<(usize, f64)>; 2],
    /// Payoffs per terminal when player 0 wins, ties and loses.
    outcomes: Vec<[[f64; 2]; 3]>,
    /// Regrets and strategy sums per (node, runout).
    tables: HashMap<(usize, Vec<Card>), [Vec<Vec<f64>>; 2]>,
    /// Weight of the iterations missing from the average because the opponent never got to
    /// the street, per (node, runout).
    missing: HashMap<(usize, Vec<Card>), f64>,
    schedule: Schedule,
    iteration: u32,
    /// Whether the opponent plays to the current street at all.
    reached: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Play {
    Train,
    Average,
    Best,
}

fn normalized(v: &[f64]) -> Vec<f64> {
    let sum: f64 = v.iter().map(|x| x.max(0.0)).sum();
    v.iter().map(|x| if sum > 0.0 { x.max(0.0) / sum } else { 1.0 / v.len() as f64 }).collect()
}

impl Reference {
    fn compatible(&self, a: usize, b: usize) -> bool {
        COMBO_MASKS[a] & COMBO_MASKS[b] == 0
    }

    fn values(&mut self, node: usize, board: &[Card], reach: &[Vec<f64>; 2], hero: usize, play: Play) -> Vec<f64> {
        let n = self.tree.nodes[node];
        let opp = 1 - hero;
        if n.kind == NodeKind::Decision && n.street as usize + 2 == board.len() {
            return self.decision(node, board, reach, hero, play);
        }
        if n.kind != NodeKind::FoldOut && board.len() < 5 {
            // Deal the next card (to a new street, or to finish an all-in).
            let mut total = vec![0.0; self.hands[hero].len()];
            for c in (0..52).map(Card).filter(|c| cards_mask(board) & c.mask() == 0) {
                let mut next = board.to_vec();
                next.push(c);
                let live = |p: usize| -> Vec<f64> {
                    let keep = |h: usize| COMBO_MASKS[h] & c.mask() == 0;
                    self.hands[p].iter().zip(&reach[p]).map(|(&(h, _), &r)| if keep(h) { r } else { 0.0 }).collect()
                };
                let sub = [live(0), live(1)];
                let before = std::mem::replace(&mut self.reached, sub[opp].iter().any(|&r| r > 0.0));
                let v = self.values(node, &next, &sub, hero, play);
                self.reached = before;
                for (i, &(h, _)) in self.hands[hero].iter().enumerate() {
                    if COMBO_MASKS[h] & c.mask() == 0 {
                        total[i] += v[i] / (52 - board.len() - 4) as f64;
                    }
                }
            }
            return total;
        }
        let outcomes = self.outcomes[n.index as usize];
        let strength = |h: usize| {
            if n.kind == NodeKind::FoldOut {
                return 0;
            }
            let b: [Card; 5] = board.try_into().unwrap();
            evaluator().board(b).rank(Card(COMBOS[h][0]), Card(COMBOS[h][1]))
        };
        let live = |h: usize| COMBO_MASKS[h] & cards_mask(board) == 0;
        let mut out = vec![0.0; self.hands[hero].len()];
        for (i, &(h, _)) in self.hands[hero].iter().enumerate().filter(|(_, x)| live(x.0)) {
            for (j, &(o, _)) in self.hands[opp].iter().enumerate().filter(|(_, x)| live(x.0)) {
                if self.compatible(h, o) && reach[opp][j] > 0.0 {
                    let mine_first = if hero == 0 { strength(h).cmp(&strength(o)) } else { strength(o).cmp(&strength(h)) };
                    out[i] += reach[opp][j] * outcomes[(1 - mine_first as i8) as usize][hero];
                }
            }
        }
        out
    }

    fn decision(&mut self, node: usize, board: &[Card], reach: &[Vec<f64>; 2], hero: usize, play: Play) -> Vec<f64> {
        let n = self.tree.nodes[node];
        let (player, actions) = (n.player as usize, n.num_actions as usize);
        let num_hands = self.hands[player].len();
        let key = (node, board.to_vec());
        let empty = || vec![vec![0.0; actions]; num_hands];
        let tables = self.tables.entry(key.clone()).or_insert_with(|| [empty(), empty()]);
        let source = if play == Play::Train { &tables[0] } else { &tables[1] };
        let sigma: Vec<Vec<f64>> = source.iter().map(|r| normalized(r)).collect();
        let mut child_values = Vec::new();
        let random = if play == Play::Train && player != hero { tremble(self.iteration) as f64 } else { 0.0 };
        for (a, c) in n.children().enumerate() {
            let mut next = reach.clone();
            let played = |s: &Vec<f64>| s[a] * (1.0 - random) + random / actions as f64;
            next[player].iter_mut().zip(&sigma).for_each(|(r, s)| *r *= played(s));
            child_values.push(self.values(c, board, &next, hero, play));
        }
        if player != hero {
            return (0..self.hands[hero].len()).map(|i| child_values.iter().map(|v| v[i]).sum()).collect();
        }
        if play == Play::Best {
            return (0..num_hands).map(|i| child_values.iter().map(|v| v[i]).fold(f64::MIN, f64::max)).collect();
        }
        let out: Vec<f64> =
            (0..num_hands).map(|i| (0..actions).map(|a| sigma[i][a] * child_values[a][i]).sum()).collect();
        if play == Play::Train {
            let u = self.schedule.discount(self.iteration);
            let clip = self.schedule.clips();
            // Where the opponent never arrives, the average only gets its due once they do.
            let missing = self.missing.entry(key.clone()).or_default();
            let share = if self.reached { 1.0 + std::mem::take(missing) * u.sums as f64 } else { 0.0 };
            if !self.reached {
                *missing = *missing * u.sums as f64 + 1.0;
            }
            let [regrets, sums] = self.tables.get_mut(&key).unwrap();
            for i in 0..num_hands {
                for a in 0..actions {
                    let d = if regrets[i][a] >= 0.0 { u.positive } else { u.negative };
                    regrets[i][a] = regrets[i][a] * d as f64 + child_values[a][i] - out[i];
                    if clip {
                        regrets[i][a] = regrets[i][a].max(0.0);
                    }
                    sums[i][a] = sums[i][a] * u.sums as f64 + share * reach[hero][i] * sigma[i][a];
                }
            }
        }
        out
    }

    fn evaluate(&mut self, board: &[Card]) -> Evaluation {
        let start = self.start();
        let mut pairs = 0.0;
        for &(a, wa) in &self.hands[0] {
            for &(b, wb) in &self.hands[1] {
                pairs += if self.compatible(a, b) { wa * wb } else { 0.0 };
            }
        }
        let mut e = Evaluation::default();
        for hero in 0..2 {
            let mut total = |play| {
                let v = self.values(0, board, &start, hero, play);
                v.iter().zip(&start[hero]).map(|(v, w)| v * w).sum::<f64>() / pairs
            };
            (e.ev[hero], e.best_response[hero]) = (total(Play::Average), total(Play::Best));
        }
        e
    }

    fn start(&self) -> [Vec<f64>; 2] {
        [0, 1].map(|p| self.hands[p].iter().map(|h| h.1).collect())
    }

    /// Overwrites the tables with those of the optimised solver, or checks that they agree.
    /// `as_of` is the last iteration whose discounts each player's tables should include.
    fn sync<C: Cell>(&mut self, solver: &Solver<C>, start: usize, as_of: [u32; 2], check: Option<f64>) {
        let hands = self.hands.clone();
        // Rounding errors are proportional to the payoffs, not to the entry they end up in.
        let floor = solver.layout.payoff_range as f64 * 1e-3;
        let mut worst: f64 = 0.0;
        for ((node, board), tables) in &mut self.tables {
            let mut place = solver.root_place();
            let path = solver.tree.path(*node);
            let mut dealt = start;
            for w in path.windows(2) {
                if solver.tree.nodes[w[1]].street > solver.tree.nodes[w[0]].street {
                    let subtree = solver.subtree_at(&place, w[1]);
                    place = solver.deal(&place, board[dealt]).unwrap().0;
                    place.tree = subtree;
                    dealt += 1;
                }
            }
            let rows = solver.raw_rows(&place, *node, as_of);
            let player = solver.tree.nodes[*node].player as usize;
            for (kind, rows) in rows.iter().enumerate() {
                let live = || hands[player].iter().enumerate().filter(|(_, h)| !rows[h.0].is_empty());
                let size = live().flat_map(|(_, h)| &rows[h.0]).fold(floor, |m, &x| m.max(x.abs() as f64));
                for (i, &(combo, _)) in live() {
                    for (mine, &theirs) in tables[kind][i].iter_mut().zip(&rows[combo]) {
                        match check {
                            Some(_) => worst = worst.max((*mine - theirs as f64).abs() / size),
                            None => *mine = theirs as f64,
                        }
                    }
                }
            }
        }
        if let Some(tolerance) = check {
            assert!(worst < tolerance, "largest relative table difference {worst:.2e}");
        }
    }
}

struct Spot {
    tree: Arc<Tree>,
    payoffs: Payoffs,
    board: Vec<Card>,
    ranges: [Range; 2],
}

fn spot(toml: &str) -> Spot {
    let config = Config::from_toml(toml).unwrap();
    let s = config.spot.clone().unwrap();
    let rules = Rules::new(&config).unwrap();
    Spot {
        tree: Arc::new(Tree::build(&rules, 1 << 20).unwrap()),
        payoffs: Payoffs::new(&rules).unwrap(),
        board: parse_cards(&s.board).unwrap(),
        ranges: [0, 1].map(|p| Range::parse(&s.ranges[p]).unwrap()),
    }
}

impl Spot {
    fn solver<C: Cell>(&self, schedule: Schedule) -> Solver<C> {
        let ranges = [&*self.ranges[0].weights, &*self.ranges[1].weights];
        let mut s = Solver::new(self.tree.clone(), &self.payoffs, &self.board, ranges, 4).unwrap();
        s.set_schedule(schedule);
        s
    }

    fn reference(self, schedule: Schedule) -> (Reference, Vec<Card>) {
        let hands = self.ranges.each_ref().map(|r| {
            let live = |c: usize| COMBO_MASKS[c] & cards_mask(&self.board) == 0;
            (0..NUM_COMBOS).filter(|&c| r.weights[c] > 0.0 && live(c)).map(|c| (c, r.weights[c] as f64)).collect()
        });
        let outcomes = self.tree.terminals.iter().map(|t| {
            [[2, 1], [1, 1], [1, 2]].map(|s: [u16; 2]| {
                let mut strength = [0; MAX_PLAYERS];
                strength[..2].copy_from_slice(&s);
                let v = self.payoffs.settle(t, &strength);
                [v[0], v[1]]
            })
        });
        let outcomes = outcomes.collect();
        let r = Reference {
            tree: self.tree,
            outcomes,
            hands,
            tables: HashMap::new(),
            missing: HashMap::new(),
            schedule,
            iteration: 0,
            reached: true,
        };
        (r, self.board)
    }
}

const DCFR: Schedule = Schedule::Dcfr { alpha: 1.5, beta: 0.0, gamma: 2.0 };

/// Steps both implementations side by side. Before each player's update the reference takes
/// over the optimised tables, so rounding cannot build up (a tie between two actions is
/// broken by rounding noise, after which trajectories differ legitimately) while any error in
/// a single update still shows. Finally the average strategies must be valued identically.
#[track_caller]
fn compare_cells<C: Cell>(toml: &str, schedule: Schedule, iterations: u32, table_tolerance: f64) {
    let s = spot(toml);
    let mut solver = s.solver::<C>(schedule);
    let (mut reference, board) = s.reference(schedule);
    let start = reference.start();
    for iteration in 1..=iterations {
        reference.iteration = iteration;
        solver.begin_iteration();
        for hero in 0..2 {
            reference.sync(&solver, board.len(), [iteration - 1 + hero as u32, iteration - 1], None);
            reference.values(0, &board, &start, hero, Play::Train);
            solver.train(hero);
            reference.sync(&solver, board.len(), [iteration, iteration - 1 + hero as u32], Some(table_tolerance));
        }
    }
    reference.sync(&solver, board.len(), [iterations; 2], None);
    let (got, expect) = (solver.evaluate(), reference.evaluate(&board));
    for p in 0..2 {
        for (g, e) in [(got.ev[p], expect.ev[p]), (got.best_response[p], expect.best_response[p])] {
            assert!((g - e).abs() < 1e-4, "player {p}: {got:?} vs reference {expect:?}");
        }
    }
}

#[track_caller]
fn compare(toml: &str, schedule: Schedule, iterations: u32) {
    compare_cells::<f32>(toml, schedule, iterations, 1e-4);
    compare_cells::<Half>(toml, schedule, iterations, 2e-3);
}

#[test]
fn matches_reference_on_a_river() {
    let toml = "[spot]\nboard = \"KsQd7h4c2s\"\npot = 4\nstacks = [9, 9]\n\
        ranges = [\"AA,KQ,87s,A5s:0.5,77\", \"KK,AQ,JTs,99:0.25,K7s\"]\n\
        [postflop]\nbet = [\"50%\", \"100%\"]\nallin_spr = 3";
    compare(toml, DCFR, 40);
    compare(toml, Schedule::DcfrPlus { alpha: 1.5, gamma: 4.0 }, 40);
    compare(toml, Schedule::Hs { gamma: 30.0, horizon: 40 }, 40);
}

#[test]
fn matches_reference_on_a_turn_with_all_ins() {
    // Two-tone board: rivers in the two missing suits are merged by the engine only.
    compare(
        "[spot]\nboard = \"KsQs7h4h\"\npot = 4\nstacks = [7, 7]\n\
         ranges = [\"AA,KQs,T9s:0.5\", \"QQ,AKs,JTs\"]\n\
         [postflop]\nbet = \"75%\"\nallin_spr = 2",
        DCFR,
        12,
    );
}

#[test]
fn matches_reference_on_a_flop() {
    // Monotone flop, so three suits are interchangeable; all-ins happen on every street.
    compare(
        "[spot]\nboard = \"Ks9s4s\"\npot = 4\nstacks = [4, 4]\nranges = [\"AA,T9s\", \"KQs,88\"]\n\
         [postflop]\nbet = \"allin\"",
        DCFR,
        3,
    );
}

#[test]
fn matches_reference_with_icm_and_rake() {
    let base = "[spot]\nboard = \"KsQs7h4h\"\npot = 4\nstacks = [7, 11]\n\
        ranges = [\"AA,KQs,T9s:0.5\", \"QQ,AKs,JTs,AcAd\"]\n[postflop]\nbet = \"75%\"\nallin_spr = 2\n";
    compare(&format!("{base}[icm]\npayouts = [50, 30, 20]\nothers = [5, 9]"), DCFR, 8);
    compare(&format!("{base}[rake]\npercent = 5\ncap = 0.6"), DCFR, 8);
}

/// A bluff-catcher facing a range of nuts and air, pot-sized all-in: the bettor bluffs half
/// as often as it value-bets and the caller calls half the time.
#[test]
fn clairvoyance_game() {
    let s = spot(
        "[spot]\nboard = \"KsQd7h4c2s\"\npot = 1\nstacks = [1, 1]\n\
         ranges = [\"AA\", \"KK,JcTc,JdTd,JhTh\"]\n[postflop]\nbet = \"allin\"\ndonk = []",
    );
    let mut solver = s.solver::<f32>(DCFR);
    (0..2000).for_each(|_| solver.step());
    let e = solver.evaluate();
    assert!(e.exploitability() < 2e-4, "{e:?}");
    // The checker wins only when air gives up: (3 - 1.5) / 6 of the time.
    assert!((e.ev[0] - 0.25).abs() < 2e-3 && (e.ev[1] - 0.75).abs() < 2e-3, "{e:?}");
}

#[test]
fn converges_on_a_flop() {
    let s = spot(SMALL_FLOP);
    let mut solver = s.solver::<Half>(DCFR);
    let mut last = f64::MAX;
    for _ in 0..6 {
        (0..30).for_each(|_| solver.step());
        let now = solver.evaluate().exploitability();
        assert!(now < last * 0.8, "{now} after {last}");
        last = now;
    }
    assert!(last / 6.0 < 0.003, "exploitability {:.3}% of the pot", last / 6.0 * 100.0);
    // Without rake the players share the pot.
    let e = solver.evaluate();
    assert!((e.ev[0] + e.ev[1] - 6.0).abs() < 1e-3, "{e:?}");
}

const SMALL_FLOP: &str = "[spot]\nboard = \"Ts7s3d\"\npot = 6\nstacks = [20, 20]\n\
    ranges = [\"TT,77,33,AT,KTs,QTs,98s,86s,AsKs,A5s\", \"JJ+,AT,KTs,JTs,AKs,AQs,T9s,65s\"]\n\
    [postflop]\nbet = \"60%\"\nmax_raises = 1";

/// Reach of the opponent hands that can be held against `combo`.
fn against(reach: &[f32], combo: usize) -> f64 {
    let compatible = |&(c, _): &(usize, &f32)| COMBO_MASKS[c] & COMBO_MASKS[combo] == 0;
    reach.iter().enumerate().filter(compatible).map(|(_, &r)| r as f64).sum()
}

#[test]
fn views_are_consistent() {
    let s = spot(SMALL_FLOP);
    let mut solver = s.solver::<f32>(DCFR);
    (0..20).for_each(|_| solver.step());

    // Hand EVs add up to the overall EV, and the equities to the whole pot.
    let root = solver.view(0, &[]).unwrap();
    let e = solver.evaluate();
    let mut share = 0.0;
    for p in 0..2 {
        let weights: Vec<f64> = (0..NUM_COMBOS).map(|c| root.reach[p][c] as f64 * against(&root.reach[1 - p], c)).collect();
        let mean = |v: &[f32]| {
            v.iter().zip(&weights).map(|(&v, w)| v as f64 * w).sum::<f64>() / weights.iter().sum::<f64>()
        };
        assert!((mean(&root.ev[p]) - e.ev[p]).abs() < 1e-4);
        share += mean(&root.equity[p]);
    }
    assert!((share - 1.0).abs() < 1e-5);

    // Check, check: the last checker's EV is the mean over all turn cards.
    let after_check = solver.tree.nodes[0].children().next().unwrap();
    let turn = solver.tree.nodes[after_check].children().next().unwrap();
    assert_eq!((solver.tree.nodes[after_check].player, solver.tree.nodes[turn].street), (1, 2));
    let flop = solver.view(after_check, &[]).unwrap();
    let mut mean = vec![0.0; NUM_COMBOS];
    let mut turns = Vec::new();
    for card in (0..52).map(Card).filter(|c| cards_mask(&s.board) & c.mask() == 0) {
        let view = solver.view(turn, &[card]).unwrap();
        for c in (0..NUM_COMBOS).filter(|&c| COMBO_MASKS[c] & card.mask() == 0 && view.reach[1][c] > 0.0) {
            mean[c] += view.ev[1][c] as f64 * against(&view.reach[0], c) / 45.0;
        }
        turns.push((card, view));
    }
    for c in (0..NUM_COMBOS).filter(|&c| flop.reach[1][c] > 0.0 && flop.strategy[0][c] > 0.0) {
        let (got, expect) = (flop.action_ev[0][c] as f64, mean[c] / against(&flop.reach[0], c));
        assert!((got - expect).abs() < 1e-4, "{} {got} {expect}", crate::cards::combo_name(c));
    }

    // Clubs and hearts are interchangeable on this board.
    let find = |name: &str| &turns.iter().find(|t| t.0 == parse_cards(name).unwrap()[0]).unwrap().1;
    let (club, heart) = (find("2c"), find("2h"));
    let swap = (0..24).find(|&g| permute_all("cdhs", g) == "hdcs").unwrap();
    for c in 0..NUM_COMBOS {
        let image = crate::cards::COMBO_PERMS[swap][c] as usize;
        assert_eq!(club.reach[0][c], heart.reach[0][image]);
        assert_eq!(club.strategy[1][c], heart.strategy[1][image]);
        assert_eq!(club.ev[0][c], heart.ev[0][image]);
    }
}

/// Image of the four suits under a permutation.
fn permute_all(suits: &str, g: usize) -> String {
    let suit = |s: char| {
        let card = parse_cards(&format!("A{s}")).unwrap()[0];
        crate::cards::permute_card(card, g).to_string().chars().nth(1).unwrap()
    };
    suits.chars().map(suit).collect()
}

/// Hands that hardly ever get somewhere have sums too small to be inverted.
#[test]
fn tiny_sums_do_not_turn_into_nan() {
    for tiny in [1e-20f32, 1e-29, 1e-31, 1e-38, 1e-40, f32::from_bits(1)] {
        let mut cells = [0.0; 2 * BLOCK];
        cells[..BLOCK].fill(tiny);
        let mut out = [Block::zero(); 2];
        // SAFETY: both hold two blocks.
        unsafe { kernels::normalize(cells.as_ptr(), 2, out.as_mut_ptr()) };
        let expected = if tiny > 1e-30 { [1.0, 0.0] } else { [0.5, 0.5] };
        assert_eq!(out.map(|x| x.to_array()[0]), expected, "{tiny:e}");
    }
}

/// With weights that grow this fast, old sums soon become as small as numbers can be.
#[test]
fn extreme_weights_stay_finite() {
    let s = spot(
        "[spot]\nboard = \"Ks9s4d3h\"\npot = 6\nstacks = [30, 30]\n\
         ranges = [\"99-66,AJs-A8s,K9s+,QTs+,JTs,T9s,98s\", \"99+,ATs+,KTs+,QJs,T8s+,97s+,AJo+\"]\n\
         [postflop]\nbet = [\"33%\", \"75%\"]\nraise = [\"60%\"]\nmax_raises = 1",
    );
    let mut solver = s.solver::<f32>(Schedule::Hs { gamma: 30.0, horizon: 300 });
    (0..300).for_each(|_| solver.step());
    let e = solver.evaluate();
    assert!(e.exploitability() < 0.01 && (e.ev[0] + e.ev[1] - 6.0).abs() < 1e-3, "{e:?}");
}
