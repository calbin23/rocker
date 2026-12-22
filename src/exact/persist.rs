//! Access to the tables for storing a solve and picking it up again.

use super::*;
use crate::simd::{BLOCK, Block, TINY};
use crate::table::{Plain, as_bytes, as_bytes_mut};

impl<C: Cell + Plain> Solver<C> {
    /// Names and contents of all tables.
    pub fn tables(&self) -> [(&'static str, &[u8]); 6] {
        let t = &self.tables;
        [
            ("regrets0", as_bytes(t.regrets[0].as_slice())),
            ("regrets1", as_bytes(t.regrets[1].as_slice())),
            ("sums0", as_bytes(t.sums[0].as_slice())),
            ("sums1", as_bytes(t.sums[1].as_slice())),
            ("meta0", as_bytes(t.meta[0].as_slice())),
            ("meta1", as_bytes(t.meta[1].as_slice())),
        ]
    }

    pub fn tables_mut(&mut self) -> [(&'static str, &mut [u8]); 6] {
        let Tables { regrets: [r0, r1], sums: [s0, s1], meta: [m0, m1] } = &mut self.tables;
        [
            ("regrets0", as_bytes_mut(r0.as_mut_slice())),
            ("regrets1", as_bytes_mut(r1.as_mut_slice())),
            ("sums0", as_bytes_mut(s0.as_mut_slice())),
            ("sums1", as_bytes_mut(s1.as_mut_slice())),
            ("meta0", as_bytes_mut(m0.as_mut_slice())),
            ("meta1", as_bytes_mut(m1.as_mut_slice())),
        ]
    }

    /// Continues counting after `iterations` that were run under `schedule` and whose tables
    /// have been restored.
    pub fn resume_at(&mut self, iterations: u32, schedule: Schedule) {
        self.schedule = schedule;
        self.iteration = 0;
        self.elapsed.truncate(1);
        (0..iterations).for_each(|_| self.begin_iteration());
    }
}

/// The average strategies of one player on their own, in steps of 1/255, cut into parts that
/// can be worked on independently.
pub struct Strategies<'a, C> {
    solver: &'a Solver<C>,
    player: usize,
    /// Betting subtree and board of the tables in each part.
    parts: Vec<Vec<(usize, usize)>>,
}

/// Cells per part, roughly.
const PART: usize = 1 << 22;

impl<C: Cell> Solver<C> {
    pub fn strategies(&self, player: usize) -> Strategies<'_, C> {
        let mut parts = vec![Vec::new()];
        let mut size = 0;
        for (t, tree) in self.layout.trees.iter().enumerate() {
            for (l, level) in self.layout.levels[tree.street as usize - 1].iter().enumerate() {
                if size >= PART {
                    parts.push(Vec::new());
                    size = 0;
                }
                parts.last_mut().unwrap().push((t, l));
                size += tree.cells_per_hand(player) * level.pad[player];
            }
        }
        Strategies { solver: self, player, parts }
    }
}

impl<C: Cell> Strategies<'_, C> {
    pub fn parts(&self) -> usize {
        self.parts.len()
    }

    /// Calls `f(cells, n)` for the strategies of every block of hands at every decision of a
    /// part: `n` blocks of table cells starting at index `cells`.
    fn for_each_block(&self, part: usize, mut f: impl FnMut(usize, usize)) {
        let layout = &self.solver.layout;
        for &(t, l) in &self.parts[part] {
            let tree = &layout.trees[t];
            let level = layout.level(tree.street, l);
            let per_block = tree.cells_per_hand(self.player) * BLOCK;
            let offset = layout.cell_offset(tree, level, self.player);
            for block in 0..level.pad[self.player] / BLOCK {
                for &n in &tree.nodes_of[self.player] {
                    let node = &tree.nodes[n];
                    f(offset + block * per_block + (node.first_seq - 1) * BLOCK, node.num_actions);
                }
            }
        }
    }

    pub fn read(&self, part: usize) -> Vec<u8> {
        let mut out = Vec::new();
        let table = self.solver.tables.sums[self.player].as_slice();
        self.for_each_block(part, |at, n| {
            let cells = &table[at..at + n * BLOCK];
            // SAFETY: the slice holds `n` blocks of cells.
            let rows: Vec<[f32; BLOCK]> =
                (0..n).map(|a| unsafe { Block::load(cells.as_ptr().add(a * BLOCK)) }.to_array()).collect();
            let scale: [f32; BLOCK] = std::array::from_fn(|i| {
                let sum: f32 = rows.iter().map(|r| r[i]).sum();
                if sum > TINY { 255.0 / sum } else { 0.0 }
            });
            for row in &rows {
                out.extend(row.iter().zip(&scale).map(|(x, s)| (x * s).round() as u8));
            }
        });
        out
    }

    /// Replaces the strategies of a part by what [`Self::read`] returned for it.
    ///
    /// # Safety
    /// Nothing else may use the solver's tables, except calls for other parts.
    pub unsafe fn write(&self, part: usize, bytes: &[u8]) -> Result<(), String> {
        let table = self.solver.tables.sums[self.player].as_ptr();
        let mut rows = bytes.chunks_exact(BLOCK);
        let mut complete = true;
        self.for_each_block(part, |at, n| {
            for a in 0..n {
                let Some(row) = rows.next() else {
                    complete = false;
                    return;
                };
                let values: [f32; BLOCK] = std::array::from_fn(|i| row[i] as f32 / 255.0);
                // SAFETY: the cells lie within the table and belong to this part alone.
                unsafe { Block::load(values.as_ptr()).store(table.add(at + a * BLOCK)) };
            }
        });
        if complete && rows.next().is_none() { Ok(()) } else { Err("the strategies do not fit the game".into()) }
    }
}
