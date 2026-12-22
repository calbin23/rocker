//! Reading strategies and values out of a solved spot.

use super::kernels::{Mode, Pass, Probe, Workspace, compatible_reach, runout_equity};
use super::*;
use crate::cards::{COMBO_PERMS, NUM_CARDS, permute_card};
use crate::simd::{BLOCK, Block};
use rayon::prelude::*;

/// Everything known about one decision node on one concrete board. Vectors are indexed by
/// combo (`0..1326`); values are only meaningful where the owner's reach is positive, and NaN for
/// hands that leave the opponent nothing to hold.
pub struct NodeView {
    pub node: usize,
    pub player: usize,
    pub board: Vec<Card>,
    /// Probability of each player holding a combo and playing to this node.
    pub reach: [Vec<f32>; 2],
    /// `strategy[action][combo]`
    pub strategy: Vec<Vec<f32>>,
    /// Expected payoff of the acting player per action.
    pub action_ev: Vec<Vec<f32>>,
    pub ev: [Vec<f32>; 2],
    /// Share of the pot won if the hand were checked down.
    pub equity: [Vec<f32>; 2],
}

/// The part of the opponent's hands that a hand must at least leave possible to have a value. With
/// fewer of them, what is computed consists of rounding errors.
const LEAST: f32 = 1e-4;

/// A street subtree on one of the solved boards, seen from a concrete board that may be a
/// suit-permuted image of it.
#[derive(Clone)]
pub(super) struct Place {
    pub tree: usize,
    pub level: usize,
    /// Suit permutation from the solved board to the concrete one.
    perm: Vec<usize>,
}

impl Place {
    /// The combo of the solved board that corresponds to a concrete combo.
    fn solved_combo(&self, combo: usize) -> usize {
        // Undo the most recent permutation last: concrete = perm[0](perm[1](... solved)).
        self.perm.iter().fold(combo, |c, &g| inverse_combo(c, g))
    }
}

fn inverse_combo(combo: usize, perm: usize) -> usize {
    static INVERSE: std::sync::LazyLock<Vec<Vec<u16>>> = std::sync::LazyLock::new(|| {
        COMBO_PERMS
            .iter()
            .map(|p| {
                let mut inv = vec![0u16; NUM_COMBOS];
                p.iter().enumerate().for_each(|(i, &j)| inv[j as usize] = i as u16);
                inv
            })
            .collect()
    });
    INVERSE[perm][combo] as usize
}

fn inverse_card(card: Card, perm: usize) -> Card {
    (0..NUM_CARDS as u8).map(Card).find(|&c| permute_card(c, perm) == card).unwrap()
}

impl<C: Cell> Solver<C> {
    pub(super) fn root_place(&self) -> Place {
        Place { tree: 0, level: 0, perm: Vec::new() }
    }

    /// Follows a card from a board to the solved board of the next street, together with the
    /// index of the child that was taken.
    pub(super) fn deal(&self, place: &Place, card: Card) -> Result<(Place, usize), String> {
        let street = self.layout.trees[place.tree].street;
        let level = self.layout.level(street, place.level);
        let solved = place.perm.iter().fold(card, |c, &g| inverse_card(c, g));
        for (i, child) in level.children.iter().enumerate() {
            let perm = if child.card == solved {
                None
            } else if let Some(&(_, g)) = child.merged.iter().find(|m| m.0 == solved) {
                Some(g)
            } else {
                continue;
            };
            let mut next = Place { tree: place.tree, level: child.level, perm: place.perm.clone() };
            next.perm.extend(perm);
            return Ok((next, i));
        }
        Err(format!("{card} cannot be dealt here"))
    }

    /// Position of a public tree node inside its street subtree.
    pub(super) fn node_in_street(&self, place: &Place, node: usize) -> usize {
        let t = &self.layout.trees[place.tree];
        t.nodes.iter().position(|n| n.tree_node == node).expect("node belongs to this street")
    }

    /// Raw table row: `[action][hand of the level]`.
    fn table_row(&self, place: &Place, node: usize, sums: bool) -> Vec<Vec<f32>> {
        let t = &self.layout.trees[place.tree];
        let level = self.layout.level(t.street, place.level);
        let node = &t.nodes[node];
        let p = node.player;
        let table = if sums { &self.tables.sums[p] } else { &self.tables.regrets[p] };
        let scale = match sums {
            true => 1.0,
            false => self.tables.meta[p].as_slice()[t.meta_base + place.level].scale,
        };
        let offset = self.layout.cell_offset(t, level, p);
        let per_block = t.cells_per_hand(p) * BLOCK;
        (0..node.num_actions)
            .map(|a| {
                let mut row = Vec::with_capacity(level.pad[p]);
                for block in 0..level.pad[p] / BLOCK {
                    let at = offset + block * per_block + (node.first_seq - 1 + a) * BLOCK;
                    let cells = &table.as_slice()[at..at + BLOCK];
                    // SAFETY: the slice holds exactly one block of cells.
                    let v = unsafe { Block::load(cells.as_ptr()) };
                    row.extend(v.to_array().map(|x| x * scale));
                }
                row
            })
            .collect()
    }

    fn average_strategy(&self, place: &Place, node: usize) -> Vec<Vec<f32>> {
        let mut rows = self.table_row(place, node, true);
        let uniform = 1.0 / rows.len() as f32;
        for i in 0..rows[0].len() {
            let sum: f32 = rows.iter().map(|r| r[i]).sum();
            rows.iter_mut().for_each(|r| r[i] = if sum > 0.0 { r[i] / sum } else { uniform });
        }
        rows
    }

    /// Strategy, reach, equity and expected values at a decision node. `runout` lists the
    /// cards dealt after the starting board; it may be longer than needed.
    pub fn view(&self, node: usize, runout: &[Card]) -> Result<NodeView, String> {
        self.look(node, runout, true)
    }

    /// As [`Self::view`], but only the strategy and the reach, which are read off the tables.
    pub fn strategy_view(&self, node: usize, runout: &[Card]) -> Result<NodeView, String> {
        self.look(node, runout, false)
    }

    fn look(&self, node: usize, runout: &[Card], values: bool) -> Result<NodeView, String> {
        let target = self.tree.nodes[node];
        if target.num_actions == 0 {
            return Err("the hand is over at this node".into());
        }
        let mut place = self.root_place();
        let mut reach = self.layout.weights.clone();
        // Reach at the start of the current street, needed to evaluate its subtree.
        let mut street_reach = reach.clone();
        let mut board = self.layout.level(self.layout.first_street, 0).board.clone();
        let mut cards = runout.iter();
        let path = self.tree.path(node);
        for step in path.windows(2) {
            let (from, to) = (step[0], step[1]);
            let here = self.node_in_street(&place, from);
            let action = to - self.tree.nodes[from].first_child as usize;
            let player = self.tree.nodes[from].player as usize;
            let sigma = self.average_strategy(&place, here);
            reach[player].iter_mut().zip(&sigma[action]).for_each(|(r, s)| *r *= s);

            let street = self.tree.nodes[from].street;
            if self.tree.nodes[to].street > street {
                let card = *cards.next().ok_or_else(|| {
                    format!("this line reaches the {}; give the board cards", crate::betting::STREET_NAMES[street as usize + 1])
                })?;
                let (next, child) = self.deal(&place, card)?;
                let child = &self.layout.level(street, place.level).children[child];
                reach = [0, 1].map(|p| {
                    let mut v: Vec<f32> = child.maps[p][0].iter().map(|&i| reach[p][i as usize]).collect();
                    v.resize(v.len() + BLOCK, 0.0);
                    v
                });
                street_reach = reach.clone();
                let t = &self.layout.trees[place.tree];
                let subtree = t.continuations.iter().find(|&&(leaf, _)| t.leaves[leaf].tree_node == to).unwrap().1;
                place = Place { tree: subtree, ..next };
                board.push(card);
            }
        }

        let here = self.node_in_street(&place, node);
        let player = target.player as usize;
        let level = self.layout.level(target.street, place.level);
        // Map vectors over the solved board's hands to concrete combos.
        let expand = |p: usize, v: &[f32]| -> Vec<f32> {
            let mut position = vec![usize::MAX; NUM_COMBOS];
            level.combos[p].iter().enumerate().for_each(|(i, &c)| position[c as usize] = i);
            (0..NUM_COMBOS).map(|c| v.get(position[place.solved_combo(c)]).copied().unwrap_or(0.0)).collect()
        };
        let mut view = NodeView {
            node,
            player,
            board,
            reach: [0, 1].map(|p| expand(p, &reach[p])),
            strategy: self.average_strategy(&place, here).iter().map(|r| expand(player, r)).collect(),
            action_ev: Vec::new(),
            ev: Default::default(),
            equity: Default::default(),
        };
        if !values {
            return Ok(view);
        }
        for hero in 0..2 {
            let compatible = compatible_reach(level, hero, &reach[1 - hero]);
            let least = LEAST * reach[1 - hero].iter().sum::<f32>();
            let known = |v: f32, c: f32| if c > least { v } else { f32::NAN };
            let per_hand = |v: &[f32]| -> Vec<f32> { v.iter().zip(&compatible).map(|(v, &c)| known(v / c, c)).collect() };
            let values = self.probe(&place, here, hero, &street_reach);
            if hero == player {
                view.action_ev = values.iter().map(|v| expand(hero, &per_hand(v))).collect();
                view.ev[hero] = (0..NUM_COMBOS)
                    .map(|c| view.action_ev.iter().zip(&view.strategy).map(|(v, s)| v[c] * s[c]).sum())
                    .collect();
            } else {
                let total: Vec<f32> = (0..values[0].len()).map(|i| values.iter().map(|v| v[i]).sum()).collect();
                view.ev[hero] = expand(hero, &per_hand(&total));
            }
            let equity = self.pool.install(|| runout_equity(&self.layout, target.street, place.level, hero, &reach[1 - hero]));
            view.equity[hero] = expand(hero, &equity.iter().zip(&compatible).map(|(&e, &c)| known(e, c)).collect::<Vec<_>>());
        }
        Ok(view)
    }

    /// Counterfactual values of every action at a node for `hero`, given both players' reach
    /// at the start of the street.
    fn probe(&self, place: &Place, node: usize, hero: usize, street_reach: &[Vec<f32>; 2]) -> Vec<Vec<f32>> {
        let t = &self.layout.trees[place.tree];
        let level = self.layout.level(t.street, place.level);
        let blocks = level.pad[hero] / BLOCK;
        let actions = vec![vec![Block::zero(); blocks]; t.nodes[node].num_actions];
        let mut probe = Probe { node, actions };
        let mut ws = Workspace::for_streets(&self.layout, t.street);
        let reach = to_blocks(&street_reach[1 - hero]);
        ws[0].reach[..reach.len()].copy_from_slice(&reach);
        let pass = Pass { layout: &self.layout, tables: &self.tables, hero, mode: Mode::Evaluate, linear: self.linear };
        // Deeper parallel levels use the shared workspaces, which start one street after the
        // first; from any later street a plain sequential pass is fast enough.
        let parallel = (t.street == self.layout.first_street).then_some(&self.workspaces[..]);
        let _exclusive = self.root_workspace.lock().unwrap();
        struct Shared<'a>(&'a mut Vec<Workspace>, &'a mut Probe);
        let shared = Shared(&mut ws, &mut probe);
        self.pool.install(move || {
            let Shared(ws, probe) = shared;
            // SAFETY: evaluation does not write to the tables, `&self` rules out training, and
            // the workspaces were sized for this street.
            unsafe { pass.run(place.tree, place.level, ws, parallel, Some(probe)) };
        });
        probe.actions.iter().map(|v| v.iter().flat_map(|x| x.to_array()).collect()).collect()
    }

    /// Replaces the average strategies, for example to measure how exploitable a strategy
    /// found by other means is. `strategy(node, board, combos, out)` fills
    /// `out[action * combos.len() + i]` for every hand of the player to act.
    pub fn set_strategy(&mut self, strategy: &(dyn Fn(usize, &[Card], &[u16], &mut [f32]) + Sync)) {
        let Solver { layout, tables, pool, .. } = self;
        let jobs: Vec<(usize, usize)> = (0..layout.trees.len())
            .flat_map(|t| (0..layout.levels[layout.trees[t].street as usize - 1].len()).map(move |l| (t, l)))
            .collect();
        pool.install(|| {
            jobs.par_iter().for_each_init(Vec::new, |rows, &(t, l)| {
                let t = &layout.trees[t];
                let level = layout.level(t.street, l);
                for node in &t.nodes {
                    let p = node.player;
                    let hands = level.combos[p].len();
                    rows.clear();
                    rows.resize(node.num_actions * hands, 0.0);
                    strategy(node.tree_node, &level.board, &level.combos[p], rows);
                    let cells = tables.sums[p].as_ptr();
                    let offset = layout.cell_offset(t, level, p);
                    let per_block = t.cells_per_hand(p) * BLOCK;
                    for (a, row) in rows.chunks_exact(hands).enumerate() {
                        for (block, part) in row.chunks(BLOCK).enumerate() {
                            let mut values = [0.0; BLOCK];
                            values[..part.len()].copy_from_slice(part);
                            let at = offset + block * per_block + (node.first_seq - 1 + a) * BLOCK;
                            // SAFETY: each job writes only the cells of its own subtree and
                            // board, and `&mut self` rules out other users.
                            unsafe { Block::load(values.as_ptr()).store(cells.add(at)) };
                        }
                    }
                }
            });
        });
    }

    /// Regrets and strategy sums of one node by concrete combo, with all discounts up to an
    /// iteration applied.
    #[cfg(test)]
    pub(super) fn raw_rows(&self, place: &Place, node: usize, as_of: [u32; 2]) -> [Vec<Vec<f32>>; 2] {
        let here = self.node_in_street(place, node);
        let t = &self.layout.trees[place.tree];
        let level = self.layout.level(t.street, place.level);
        let p = t.nodes[here].player;
        let updated = self.tables.meta[p].as_slice()[t.meta_base + place.level].updated;
        let logs = [updated, as_of[p].max(updated)].map(|i| self.elapsed[i as usize].logs);
        let factor = |kind: usize| (logs[1][kind] - logs[0][kind]).exp() as f32;
        [false, true].map(|sums| {
            let mut rows = self.table_row(place, here, sums);
            for x in rows.iter_mut().flatten() {
                *x *= if sums { factor(2) } else { factor((*x < 0.0) as usize) };
            }
            (0..NUM_COMBOS)
                .map(|c| {
                    let solved = place.solved_combo(c) as u16;
                    match level.combos[p].iter().position(|&x| x == solved) {
                        Some(i) => rows.iter().map(|r| r[i]).collect(),
                        None => Vec::new(),
                    }
                })
                .collect()
        })
    }

    #[cfg(test)]
    pub(super) fn subtree_at(&self, place: &Place, node: usize) -> usize {
        let t = &self.layout.trees[place.tree];
        t.continuations.iter().find(|&&(leaf, _)| t.leaves[leaf].tree_node == node).unwrap().1
    }
}
