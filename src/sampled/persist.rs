//! Access to the tables for storing a solve and picking it up again.

use super::*;
use crate::table::{as_bytes, as_bytes_mut};
use std::ops::Range;

impl Solver {
    /// Names and contents of all tables.
    pub fn tables(&self) -> Vec<(&'static str, &[u8])> {
        let mut all = vec![("regrets", as_bytes(self.regrets.as_slice())), ("sums", as_bytes(self.sums.as_slice()))];
        all.extend(self.line.tables());
        all
    }

    pub fn tables_mut(&mut self) -> Vec<(&'static str, &mut [u8])> {
        let mut all = vec![("regrets", as_bytes_mut(self.regrets.as_mut_slice())), ("sums", as_bytes_mut(self.sums.as_mut_slice()))];
        all.extend(self.line.tables_mut());
        all
    }

    /// How often hands stray from their strategies on a line that was played, which is needed
    /// besides these to know who holds what.
    pub fn slip_table(&self) -> Option<(&'static str, &[u8])> {
        self.line.tables().into_iter().next()
    }

    pub fn slip_table_mut(&mut self) -> Option<(&'static str, &mut [u8])> {
        self.line.tables_mut().into_iter().next()
    }

    /// Continues with the deal after `deals` whose tables have been restored.
    pub fn resume_at(&mut self, deals: u64) {
        self.deals = deals;
    }

    /// Threads that work on the solve.
    pub fn threads(&self) -> usize {
        self.pool.current_num_threads()
    }

    pub fn strategies(&self) -> Strategies<'_> {
        let mut parts = Vec::new();
        for n in self.tree.nodes.iter().filter(|n| n.kind == NodeKind::Decision) {
            let actions = n.num_actions as usize;
            let first = self.offsets[n.index as usize] as usize;
            let cells = first..first + node_cells(n.street, n.num_actions, &self.cards) as usize;
            // Whole rows per part.
            let step = PART / actions * actions;
            parts.extend(cells.clone().step_by(step).map(|at| (at..(at + step).min(cells.end), actions)));
        }
        let mut grouped: Vec<Vec<(Range<usize>, usize)>> = vec![Vec::new()];
        let mut size = 0;
        for part in parts {
            if size >= PART {
                grouped.push(Vec::new());
                size = 0;
            }
            size += part.0.len();
            grouped.last_mut().unwrap().push(part);
        }
        Strategies { solver: self, parts: grouped }
    }
}

/// Cells per part, roughly.
const PART: usize = 1 << 22;

/// The average strategies on their own, in steps of 1/255, cut into parts that can be worked on
/// independently.
pub struct Strategies<'a> {
    solver: &'a Solver,
    /// Cells and number of actions of consecutive decisions.
    parts: Vec<Vec<(Range<usize>, usize)>>,
}

impl Strategies<'_> {
    pub fn parts(&self) -> usize {
        self.parts.len()
    }

    pub fn read(&self, part: usize) -> Vec<u8> {
        let mut out = Vec::new();
        for (cells, n) in &self.parts[part] {
            let tables = [&self.solver.sums, &self.solver.regrets].map(|t| &t.as_slice()[cells.clone()]);
            for (sums, regrets) in tables[0].chunks_exact(*n).zip(tables[1].chunks_exact(*n)) {
                // Situations that came up too rarely for an average have regrets at least.
                let total = |row: &[f32]| row.iter().map(|x| x.max(0.0)).sum::<f32>();
                let row = if total(sums) > TINY { sums } else { regrets };
                let sum = total(row);
                let scale = if sum > TINY { 255.0 / sum } else { 0.0 };
                out.extend(row.iter().map(|x| (x.max(0.0) * scale).round() as u8));
            }
        }
        out
    }

    /// Replaces the strategies of a part by what [`Self::read`] returned for it.
    ///
    /// # Safety
    /// Nothing else may use the solver's tables, except calls for other parts.
    pub unsafe fn write(&self, part: usize, bytes: &[u8]) -> Result<(), String> {
        let cells = self.parts[part].iter().flat_map(|(cells, _)| cells.clone());
        if self.parts[part].iter().map(|(cells, _)| cells.len()).sum::<usize>() != bytes.len() {
            return Err("the strategies do not fit the game".into());
        }
        for (cell, &b) in cells.zip(bytes) {
            // Untouched memory is zero already and need not be claimed.
            if b != 0 {
                // SAFETY: the cells lie within the table and belong to this part alone.
                unsafe { *self.solver.sums.as_ptr().add(cell) = b as f32 / 255.0 };
            }
        }
        Ok(())
    }
}
