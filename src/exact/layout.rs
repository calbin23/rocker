//! Static data of an exact solve: compiled betting subtrees and the boards they are played on.
//!
//! The betting tree is cut into one subtree per street. A subtree is stored in *sequence
//! form*: every action a player can take in it is a numbered "sequence" (0 = nothing done
//! yet on this street), so a player's reach at any node or leaf is one number per hand and
//! sequence.
//!
//! A [`Level`] is a concrete board. Runouts that are equivalent under a suit permutation
//! preserving the board and both ranges are solved once ([`ChanceChild::maps`]).

use crate::betting::{MAX_PLAYERS, RIVER};
use crate::cards::*;
use crate::eval::evaluator;
use crate::payoff::Payoffs;
use crate::simd::{BLOCK, padded};
use crate::tree::{NodeKind, Tree};
use rayon::prelude::*;

pub const MAX_ACTIONS: usize = 16;
/// Size of one row of the per-card sums, used to pre-scale card indices.
const CARD_STRIDE: u16 = 32;

pub struct StreetNode {
    pub player: usize,
    pub num_actions: usize,
    /// Last sequence of each player before this node.
    pub parent_seq: [usize; 2],
    /// The node's actions are sequences `first_seq..first_seq + num_actions` of `player`.
    pub first_seq: usize,
    /// Position of the first child in `StreetTree::children`.
    pub first_child: usize,
    pub tree_node: usize,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LeafKind {
    Fold,
    /// Hands are compared on the final board.
    Showdown,
    /// All-in before the river: the remaining cards are dealt without betting.
    Runout,
    /// Play continues on the next street in this subtree.
    Street(usize),
}

pub struct Leaf {
    pub kind: LeafKind,
    pub seq: [usize; 2],
    /// Payoff of each player for winning, tying and losing (all equal after a fold).
    pub payoff: [[f32; 3]; 2],
    pub tree_node: usize,
}

/// How one player's terminal values are computed. The value of a terminal depends on the
/// cards only through the opponent's reach there, i.e. through the opponent's sequence, so
/// each distinct sequence is one SIMD lane.
#[derive(Default)]
pub struct Lanes {
    /// Opponent sequence of each lane; lanes that reach a showdown come first.
    pub seqs: Vec<usize>,
    pub num_showdown: usize,
    pub values: Vec<LaneValue>,
}

/// `value = strength * wins_and_ties + tie * ties + total * reach`
#[derive(Clone, Copy)]
pub struct LaneValue {
    /// Where the result goes: index into the node/leaf value array.
    pub target: usize,
    pub lane: usize,
    pub strength: f32,
    pub tie: f32,
    pub total: f32,
}

pub struct StreetTree {
    pub street: u8,
    /// Parents come before children.
    pub nodes: Vec<StreetNode>,
    /// Children as value indices: nodes first, then leaves.
    pub children: Vec<usize>,
    pub leaves: Vec<Leaf>,
    pub num_seqs: [usize; 2],
    /// Indices of each player's nodes, in order.
    pub nodes_of: [Vec<usize>; 2],
    /// Indexed by the player whose values are computed.
    pub lanes: [Lanes; 2],
    /// Leaves that continue on the next street: `(leaf, subtree)`.
    pub continuations: Vec<(usize, usize)>,
    /// First table cell of each player's data, before multiplying by the level offset.
    pub cell_base: [usize; 2],
    /// First per-table metadata entry (one per level).
    pub meta_base: usize,
}

impl StreetTree {
    /// Cells per hand in each table.
    pub fn cells_per_hand(&self, player: usize) -> usize {
        self.num_seqs[player] - 1
    }
}

/// Where to find the reach a hand beats in running sums over the opponent's hands, which are
/// sorted by strength. There is one running sum over all hands and one per card (over the
/// hands holding that card); every sum starts with a zero row.
///
/// Rows are stored multiplied by [`ROW_SCALE`].
#[derive(Clone, Copy, Default)]
#[repr(C, align(8))]
pub struct Query {
    /// Sum over all weaker hands, and over all hands that are not stronger.
    pub weaker: u16,
    pub equal: u16,
    /// The same for the hands holding the first and the second card.
    pub weaker_with: [u16; 2],
    pub equal_with: [u16; 2],
    /// All hands with the first and the second card.
    pub all_with: [u16; 2],
}

/// Rows are 32 bytes and x86 scales an index by at most 8, so four is folded into the index.
pub const ROW_SCALE: usize = 4;

/// Everything needed to compare one player's hands with the opponent's on a full board.
#[derive(Default)]
pub struct Matchup {
    pub queries: Vec<Query>,
    /// Rows of the per-card sums that each opponent hand is added to.
    pub slots: Vec<[u16; 2]>,
    /// First row (always zero) of every card's running sum.
    pub starts: Vec<u16>,
}

pub struct ChanceChild {
    pub card: Card,
    pub level: usize,
    /// `maps[p][0][i]` is the parent-level index of child hand `i`; further entries give its
    /// images under the suit permutations of the merged runouts.
    pub maps: [Vec<Vec<u16>>; 2],
    /// Other cards represented by this child and the permutation taking `card` to them.
    pub merged: Vec<(Card, usize)>,
}

pub struct Level {
    pub board: Vec<Card>,
    /// Live combos of each player, sorted by strength on the river.
    pub combos: [Vec<u16>; 2],
    /// `combos[p].len()` rounded up to whole vectors. Index `pad[p]` means "no such hand".
    pub pad: [usize; 2],
    /// Pre-scaled card indices of each hand.
    pub cards: [Vec<[u16; 2]>; 2],
    /// Position of the same two cards in the opponent's list, or the opponent's `pad`.
    pub same: [Vec<u16>; 2],
    /// River only: how each player's hands fare against the other's.
    pub matchups: [Matchup; 2],
    pub children: Vec<ChanceChild>,
    /// Hands that are images of each other under the board's suit symmetry. Merging runouts is
    /// only valid while such hands play identically, but rounding noise can tip two of them
    /// into different actions, so their values are averaged. Empty on the river, where no
    /// further cards are merged.
    pub orbits: [Vec<Vec<u16>>; 2],
    /// Hands (padded) in all earlier levels of this street.
    pub hands_before: [usize; 2],
}

pub struct Layout {
    pub trees: Vec<StreetTree>,
    /// Boards per street, indexed by `street - 1`.
    pub levels: [Vec<Level>; 3],
    pub first_street: u8,
    /// Initial range of each player over the hands of the first level.
    pub weights: [Vec<f32>; 2],
    pub num_cells: [usize; 2],
    pub num_meta: usize,
    /// Largest possible gain or loss relative to the mean payoff; bounds regret growth.
    pub payoff_range: f32,
}

impl Layout {
    pub fn new(tree: &Tree, payoffs: &Payoffs, board: &[Card], ranges: [&[f32; NUM_COMBOS]; 2]) -> Result<Layout, String> {
        assert_eq!(tree.rules.num_players, 2);
        let first_street = board.len() as u8 - 2;
        let levels = build_levels(board, ranges);
        for p in 0..2 {
            if levels[first_street as usize - 1][0].combos[p].is_empty() {
                return Err(format!("the range of {} is empty on this board", tree.rules.names[p]));
            }
        }
        let first = &levels[first_street as usize - 1][0];
        let weights = [0, 1].map(|p| {
            let mut w: Vec<f32> = first.combos[p].iter().map(|&c| ranges[p][c as usize]).collect();
            w.resize(first.pad[p] + BLOCK, 0.0);
            w
        });
        let blocked = |a: u16| first.combos[1].iter().any(|&b| COMBO_MASKS[a as usize] & COMBO_MASKS[b as usize] == 0);
        if !first.combos[0].iter().any(|&a| blocked(a)) {
            return Err("the two ranges cannot be dealt together on this board".into());
        }

        let mut layout = Layout {
            trees: Vec::new(),
            levels,
            first_street,
            weights,
            num_cells: [0; 2],
            num_meta: 0,
            payoff_range: 0.0,
        };
        layout.compile(tree, payoffs, 0)?;
        for t in &mut layout.trees {
            let levels = &layout.levels[t.street as usize - 1];
            t.meta_base = layout.num_meta;
            layout.num_meta += levels.len();
            for p in 0..2 {
                t.cell_base[p] = layout.num_cells[p];
                let hands = levels.last().map_or(0, |l| l.hands_before[p] + l.pad[p]);
                layout.num_cells[p] += hands * t.cells_per_hand(p);
            }
            let payoffs = t.leaves.iter().filter(|l| !matches!(l.kind, LeafKind::Street(_))).flat_map(|l| l.payoff);
            for v in payoffs.flatten() {
                layout.payoff_range = layout.payoff_range.max(2.0 * v.abs());
            }
        }
        Ok(layout)
    }

    pub fn level(&self, street: u8, index: usize) -> &Level {
        &self.levels[street as usize - 1][index]
    }

    /// First cell of a player's table for one subtree and board.
    pub fn cell_offset(&self, tree: &StreetTree, level: &Level, player: usize) -> usize {
        tree.cell_base[player] + level.hands_before[player] * tree.cells_per_hand(player)
    }

    /// Number of ways to deal the next card once both hands are known.
    pub fn cards_to_come(street: u8) -> f32 {
        // 52 minus the board minus four hole cards.
        (52 - (street as usize + 2) - 4) as f32
    }

    /// Compiles the street subtree rooted at a public tree node, then everything after it.
    fn compile(&mut self, tree: &Tree, payoffs: &Payoffs, root: usize) -> Result<usize, String> {
        let id = self.trees.len();
        let street = tree.nodes[root].street;
        let mut t = StreetTree {
            street,
            nodes: Vec::new(),
            children: Vec::new(),
            leaves: Vec::new(),
            num_seqs: [1, 1],
            nodes_of: Default::default(),
            lanes: Default::default(),
            continuations: Vec::new(),
            cell_base: [0; 2],
            meta_base: 0,
        };
        // Children are recorded as `Ok(node)` / `Err(leaf)` until the node count is known.
        let mut children: Vec<Result<usize, usize>> = Vec::new();
        let mut stack = vec![(root, [0usize, 0usize], None)];
        while let Some((n, seq, slot)) = stack.pop() {
            let node = tree.nodes[n];
            let is_node = node.kind == NodeKind::Decision && node.street == street;
            if let Some(slot) = slot {
                children[slot] = if is_node { Ok(t.nodes.len()) } else { Err(t.leaves.len()) };
            }
            if is_node {
                let player = node.player as usize;
                let num_actions = node.num_actions as usize;
                if num_actions > MAX_ACTIONS {
                    return Err(format!("at most {MAX_ACTIONS} actions per decision are supported"));
                }
                let first_seq = t.num_seqs[player];
                t.num_seqs[player] += num_actions;
                t.nodes_of[player].push(t.nodes.len());
                let first_child = children.len();
                children.extend(std::iter::repeat_n(Ok(0), num_actions));
                t.nodes.push(StreetNode {
                    player,
                    num_actions,
                    parent_seq: seq,
                    first_seq,
                    first_child,
                    tree_node: n,
                });
                for (a, c) in node.children().enumerate().rev() {
                    let mut child_seq = seq;
                    child_seq[player] = first_seq + a;
                    stack.push((c, child_seq, Some(first_child + a)));
                }
            } else {
                let mut payoff = [[0.0f32; 3]; 2];
                let kind = match node.kind {
                    NodeKind::Decision => LeafKind::Street(usize::MAX),
                    kind => {
                        let terminal = &tree.terminals[node.index as usize];
                        for (outcome, strength) in [[2u16, 1], [1, 1], [1, 2]].into_iter().enumerate() {
                            let mut s = [0; MAX_PLAYERS];
                            s[..2].copy_from_slice(&strength);
                            let v = payoffs.settle(terminal, &s);
                            payoff[0][outcome] = v[0] as f32;
                            payoff[1][2 - outcome] = v[1] as f32;
                        }
                        match kind {
                            NodeKind::FoldOut => LeafKind::Fold,
                            _ if terminal.street == RIVER => LeafKind::Showdown,
                            _ => LeafKind::Runout,
                        }
                    }
                };
                t.leaves.push(Leaf { kind, seq, payoff, tree_node: n });
            }
        }
        let num_nodes = t.nodes.len();
        t.children = children.into_iter().map(|c| c.unwrap_or_else(|leaf| num_nodes + leaf)).collect();
        t.lanes = [0, 1].map(|p| build_lanes(&t, p));
        self.trees.push(t);

        for leaf in 0..self.trees[id].leaves.len() {
            if matches!(self.trees[id].leaves[leaf].kind, LeafKind::Street(_)) {
                let subtree = self.compile(tree, payoffs, self.trees[id].leaves[leaf].tree_node)?;
                self.trees[id].leaves[leaf].kind = LeafKind::Street(subtree);
                self.trees[id].continuations.push((leaf, subtree));
            }
        }
        Ok(id)
    }
}

fn build_lanes(t: &StreetTree, player: usize) -> Lanes {
    let mut lanes = Lanes::default();
    let terminal = |showdown: bool| {
        t.leaves.iter().enumerate().filter(move |(_, l)| match l.kind {
            LeafKind::Fold => !showdown,
            LeafKind::Showdown | LeafKind::Runout => showdown,
            LeafKind::Street(_) => false,
        })
    };
    for showdown in [true, false] {
        for (i, leaf) in terminal(showdown) {
            let seq = leaf.seq[1 - player];
            let lane = lanes.seqs.iter().position(|&s| s == seq).unwrap_or_else(|| {
                lanes.seqs.push(seq);
                lanes.seqs.len() - 1
            });
            let [win, tie, lose] = leaf.payoff[player];
            lanes.values.push(LaneValue {
                target: t.nodes.len() + i,
                lane,
                strength: if showdown { (win - lose) / 2.0 } else { 0.0 },
                tie: if showdown { tie - (win + lose) / 2.0 } else { 0.0 },
                total: lose,
            });
        }
        if showdown {
            lanes.num_showdown = lanes.seqs.len();
        }
    }
    lanes
}

/// Suit permutations that leave the board and both ranges unchanged. Index 0 is the identity.
fn symmetries(board: &[Card], ranges: [&[f32; NUM_COMBOS]; 2]) -> Vec<usize> {
    let mask = cards_mask(board);
    (0..24)
        .filter(|&g| {
            let image = board.iter().fold(0, |m, &c| m | permute_card(c, g).mask());
            image == mask
                && ranges.iter().all(|r| (0..NUM_COMBOS).all(|c| r[c] == r[COMBO_PERMS[g][c] as usize]))
        })
        .collect()
}

/// Next cards up to symmetry: `(representative, other cards with a permutation onto them,
/// permutations that fix the representative)`.
type Orbit = (Card, Vec<(Card, usize)>, Vec<usize>);

fn next_cards(board: &[Card], group: &[usize]) -> Vec<Orbit> {
    let mut seen = cards_mask(board);
    let mut orbits = Vec::new();
    for c in (0..52).map(Card) {
        if seen & c.mask() != 0 {
            continue;
        }
        let mut merged = Vec::new();
        seen |= c.mask();
        for &g in group {
            let image = permute_card(c, g);
            if seen & image.mask() == 0 {
                seen |= image.mask();
                merged.push((image, g));
            }
        }
        let stabilizer = group.iter().copied().filter(|&g| permute_card(c, g) == c).collect();
        orbits.push((c, merged, stabilizer));
    }
    orbits
}

fn build_levels(board: &[Card], ranges: [&[f32; NUM_COMBOS]; 2]) -> [Vec<Level>; 3] {
    let mut levels: [Vec<Level>; 3] = Default::default();
    let first = board.len() - 3;
    let live: [Vec<u16>; 2] = ranges.map(|r| {
        (0..NUM_COMBOS as u16).filter(|&c| r[c as usize] > 0.0 && COMBO_MASKS[c as usize] & cards_mask(board) == 0).collect()
    });
    levels[first] = vec![new_level(board.to_vec(), live)];
    let mut groups = vec![symmetries(board, ranges)];
    for street in first..2 {
        for (level, group) in levels[street].iter_mut().zip(&groups) {
            level.orbits = [0, 1].map(|p| orbits(&level.combos[p], group));
        }
        // One entry per (parent, orbit), in order.
        let mut jobs = Vec::new();
        for (parent, group) in groups.iter().enumerate() {
            for orbit in next_cards(&levels[street][parent].board, group) {
                jobs.push((parent, orbit));
            }
        }
        let parents = &levels[street];
        let built: Vec<(Level, ChanceChild)> = jobs
            .par_iter()
            .enumerate()
            .map(|(index, (parent, (card, merged, _)))| build_child(&parents[*parent], index, *card, merged))
            .collect();
        let mut children_of: Vec<Vec<ChanceChild>> = (0..parents.len()).map(|_| Vec::new()).collect();
        let mut next: Vec<Level> = Vec::with_capacity(built.len());
        for ((level, child), (parent, _)) in built.into_iter().zip(&jobs) {
            children_of[*parent].push(child);
            next.push(level);
        }
        let mut before = [0; 2];
        for l in &mut next {
            l.hands_before = before;
            (0..2).for_each(|p| before[p] += l.pad[p]);
        }
        for (l, c) in levels[street].iter_mut().zip(children_of) {
            l.children = c;
        }
        groups = jobs.into_iter().map(|(_, (_, _, stabilizer))| stabilizer).collect();
        levels[street + 1] = next;
    }
    levels
}

fn orbits(combos: &[u16], group: &[usize]) -> Vec<Vec<u16>> {
    if group.len() < 2 {
        return Vec::new();
    }
    let position = |c: u16| combos.binary_search(&c).expect("ranges are symmetric") as u16;
    let mut result = Vec::new();
    for (i, &c) in combos.iter().enumerate() {
        let mut orbit: Vec<u16> = group.iter().map(|&g| position(COMBO_PERMS[g][c as usize])).collect();
        orbit.sort_unstable();
        orbit.dedup();
        if orbit.len() > 1 && orbit[0] as usize == i {
            result.push(orbit);
        }
    }
    result
}

fn build_child(parent: &Level, index: usize, card: Card, merged: &[(Card, usize)]) -> (Level, ChanceChild) {
    let mut board = parent.board.clone();
    board.push(card);
    let live = [0, 1].map(|p| {
        parent.combos[p].iter().copied().filter(|&c| COMBO_MASKS[c as usize] & card.mask() == 0).collect::<Vec<_>>()
    });
    let level = new_level(board, live);
    let maps = [0, 1].map(|p| {
        let mut position = vec![u16::MAX; NUM_COMBOS];
        for (i, &c) in parent.combos[p].iter().enumerate() {
            position[c as usize] = i as u16;
        }
        std::iter::once(0)
            .chain(merged.iter().map(|&(_, g)| g))
            .map(|g| {
                let mut map: Vec<u16> =
                    level.combos[p].iter().map(|&c| position[COMBO_PERMS[g][c as usize] as usize]).collect();
                debug_assert!(map.iter().all(|&i| i != u16::MAX));
                map.resize(level.pad[p], parent.pad[p] as u16);
                map
            })
            .collect()
    });
    (level, ChanceChild { card, level: index, maps, merged: merged.to_vec() })
}

fn new_level(board: Vec<Card>, mut combos: [Vec<u16>; 2]) -> Level {
    let mut strength = [0u16; NUM_COMBOS];
    let river = board.len() == 5;
    if river {
        evaluator().eval_all(board[..].try_into().unwrap(), &mut strength);
        for list in &mut combos {
            // Equally strong hands are shuffled: when neighbours share a card, each addition to
            // that card's sum has to wait for the previous one.
            list.sort_unstable_by_key(|&c| (strength[c as usize], (c as u32).wrapping_mul(0x9E37_79B1)));
        }
    }
    let pad = [0, 1].map(|p| padded(combos[p].len()));
    let cards = [0, 1].map(|p| {
        combos[p].iter().map(|&c| COMBOS[c as usize].map(|card| card as u16 * CARD_STRIDE)).collect::<Vec<_>>()
    });
    let same = [0, 1].map(|p| {
        let mut position = vec![pad[1 - p] as u16; NUM_COMBOS];
        for (i, &c) in combos[1 - p].iter().enumerate() {
            position[c as usize] = i as u16;
        }
        combos[p].iter().map(|&c| position[c as usize]).collect::<Vec<_>>()
    });
    let matchups = [0, 1].map(|p| if river { matchup(&combos[p], &combos[1 - p], &strength) } else { Matchup::default() });
    Level { board, combos, pad, cards, same, matchups, children: Vec::new(), orbits: Default::default(), hands_before: [0; 2] }
}

fn matchup(own: &[u16], other: &[u16], strength: &[u16; NUM_COMBOS]) -> Matchup {
    // Opponent hands holding each card, weakest first.
    let mut holding: [Vec<u16>; NUM_CARDS] = std::array::from_fn(|_| Vec::new());
    for &c in other {
        COMBOS[c as usize].iter().for_each(|&card| holding[card as usize].push(strength[c as usize]));
    }
    let mut starts = Vec::with_capacity(NUM_CARDS);
    let mut rows = 0;
    for list in &holding {
        starts.push(rows);
        rows += list.len() + 1;
    }
    let scaled = |row: usize| u16::try_from(row * ROW_SCALE).expect("at most 2704 rows");
    let mut next = starts.clone();
    let slots = other
        .iter()
        .map(|&c| {
            COMBOS[c as usize].map(|card| {
                next[card as usize] += 1;
                scaled(next[card as usize])
            })
        })
        .collect();
    let all: Vec<u16> = other.iter().map(|&c| strength[c as usize]).collect();
    let queries = own
        .iter()
        .map(|&c| {
            let mine = strength[c as usize];
            let below = |list: &[u16]| list.partition_point(|&s| s < mine);
            let upto = |list: &[u16]| list.partition_point(|&s| s <= mine);
            let cards = COMBOS[c as usize].map(usize::from);
            Query {
                weaker: scaled(below(&all)),
                equal: scaled(upto(&all)),
                weaker_with: cards.map(|k| scaled(starts[k] + below(&holding[k]))),
                equal_with: cards.map(|k| scaled(starts[k] + upto(&holding[k]))),
                all_with: cards.map(|k| scaled(starts[k] + holding[k].len())),
            }
        })
        .collect();
    Matchup { queries, slots, starts: starts.into_iter().map(scaled).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level_counts(board: &str, range: &str) -> (usize, usize) {
        let r = crate::range::Range::parse(range).unwrap();
        let levels = build_levels(&parse_cards(board).unwrap(), [&r.weights, &r.weights]);
        // Every concrete runout must be represented exactly once.
        let concrete: usize = levels[0][0]
            .children
            .iter()
            .map(|t| {
                let rivers = &levels[1][t.level].children;
                (1 + t.merged.len()) * rivers.iter().map(|r| 1 + r.merged.len()).sum::<usize>()
            })
            .sum();
        assert_eq!(concrete, 49 * 48);
        (levels[1].len(), levels[2].len())
    }

    #[test]
    fn suit_symmetry_merges_runouts() {
        // Rainbow with distinct ranks: nothing to merge.
        assert_eq!(level_counts("As7h2d", "random"), (49, 49 * 48));
        // Two-tone: the two absent suits are interchangeable.
        let (turns, rivers) = level_counts("As7s2d", "random");
        assert_eq!(turns, 36);
        assert!(rivers < 49 * 48 * 2 / 3);
        // Monotone: three interchangeable suits.
        assert_eq!(level_counts("As7s2s", "random").0, 10 + 13);
        // A range that treats suits differently must not be merged.
        assert_eq!(level_counts("As7s2s", "AhKh,QQ,JJ").0, 10 + 26);
    }

    #[test]
    fn queries_find_the_beaten_hands() {
        let r = crate::range::Range::full();
        let levels = build_levels(&parse_cards("AsKd7h2c2d").unwrap(), [&r.weights, &r.weights]);
        let l = &levels[2][0];
        assert_eq!(l.combos[0].len(), 1081);
        let mut strength = [0; NUM_COMBOS];
        evaluator().eval_all(l.board[..].try_into().unwrap(), &mut strength);
        let m = &l.matchups[0];
        for (q, &mine) in m.queries.iter().zip(&l.combos[0]).step_by(7) {
            let count = |f: &dyn Fn(u16) -> bool| l.combos[1].iter().filter(|&&c| f(c)).count();
            let (s, cards) = (strength[mine as usize], COMBOS[mine as usize]);
            assert_eq!(q.weaker as usize / ROW_SCALE, count(&|c| strength[c as usize] < s));
            assert_eq!(q.equal as usize / ROW_SCALE, count(&|c| strength[c as usize] <= s));
            for (k, card) in cards.into_iter().enumerate() {
                let start = m.starts[card as usize] as usize / ROW_SCALE;
                let with = |c: u16| COMBOS[c as usize].contains(&card);
                let row = |x: [u16; 2]| x[k] as usize / ROW_SCALE - start;
                assert_eq!(row(q.weaker_with), count(&|c| with(c) && strength[c as usize] < s));
                assert_eq!(row(q.equal_with), count(&|c| with(c) && strength[c as usize] <= s));
                assert_eq!(row(q.all_with), 46);
            }
        }
    }
}
