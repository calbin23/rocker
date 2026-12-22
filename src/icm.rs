//! Independent Chip Model (Malmuth-Harville) equities.
//!
//! Two methods are used:
//!
//! * With nobody outside the table, dynamic programming over subsets of players is exact
//!   and takes at most 512 states.
//! * With other tables, equities are integrals over exponential clocks (each player's
//!   clock has rate = stack; players finish in clock order), evaluated on the fixed
//!   double-exponential grid of DE-ICM (Inariba, arXiv:2610.06028).
//!
//! A solver evaluates thousands of terminal nodes that differ only in the stacks *at this
//! table*. The rest of the field is therefore folded once, per quadrature node, into
//! `tail[k]` = expected prize of a player who has `k` table opponents ahead of them. After
//! that an evaluation costs the same for a 20-player and a 4,000-player field.

use rayon::prelude::*;

/// Largest number of players at one table.
pub const MAX_TABLE: usize = 9;

/// Headroom constant of the quadrature normalisation (see the paper, section 3.2).
const HEADROOM: f64 = 20.0;

#[derive(Clone)]
struct GridNode {
    t: f64,
    weight: f64,
    tail: [f64; MAX_TABLE],
}

#[derive(Clone)]
pub struct Icm {
    payouts: Vec<f64>,
    num_others: usize,
    /// Stacks are multiplied by this before being used as clock rates.
    rate_scale: f64,
    /// Empty when the exact method applies.
    grid: Vec<GridNode>,
}

impl Icm {
    /// `payouts[0]` is first prize. `others` are the stacks of players at other tables and
    /// `table_chips` the total chips at this table (constant throughout a hand).
    pub fn new(payouts: &[f64], others: &[f64], table_chips: f64) -> Result<Self, String> {
        if payouts.is_empty() || payouts.iter().any(|p| !p.is_finite() || *p < 0.0) {
            return Err("ICM needs at least one payout, and none may be negative".into());
        }
        if payouts.windows(2).any(|w| w[0] < w[1]) {
            return Err("ICM payouts must be listed from first place down".into());
        }
        if others.iter().any(|s| !s.is_finite() || *s <= 0.0) {
            return Err("stacks of players at other tables must be positive".into());
        }
        let largest = others.iter().fold(table_chips, |m, &s| m.max(s));
        let rate_scale = 1.0 / (HEADROOM * largest);
        let mut icm = Icm { payouts: payouts.to_vec(), num_others: others.len(), rate_scale, grid: Vec::new() };
        if !others.is_empty() {
            icm.build_grid(others);
        }
        Ok(icm)
    }

    pub fn payouts(&self) -> &[f64] {
        &self.payouts
    }

    pub fn num_others(&self) -> usize {
        self.num_others
    }

    fn payout(&self, place: usize) -> f64 {
        self.payouts.get(place).copied().unwrap_or(0.0)
    }

    fn build_grid(&mut self, others: &[f64]) {
        let n = (others.len() + MAX_TABLE) as f64;
        // Step size from the predicted discretisation error 2/n * exp(-28 / ((n-1) h^2)),
        // capped at 1/8 as in the paper; 1e-12 is far below the f32 precision of the solver.
        let h = (28.0 / ((n - 1.0) * (2.0 / (n * 1e-12)).ln())).sqrt().min(0.125);
        let (left, right) = (-3.75, 27.5);
        let count = ((right - left) / h).ceil() as usize;
        let rates: Vec<f64> = others.iter().map(|s| s * self.rate_scale).collect();
        let paid = self.payouts.len();
        self.grid = (0..count)
            .into_par_iter()
            .map(|i| {
                let x = left + i as f64 * h;
                let t = (x - (-x).exp()).exp();
                let weight = h * (1.0 + (-x).exp()) * t;
                // dist[r] = probability that exactly r outside players finish before time t.
                let mut dist = vec![0.0; paid];
                dist[0] = 1.0;
                let mut top = 0;
                for &s in &rates {
                    let behind = (-s * t).exp();
                    let ahead = -(-s * t).exp_m1();
                    top = (top + 1).min(paid - 1);
                    for r in (1..=top).rev() {
                        dist[r] = dist[r] * behind + dist[r - 1] * ahead;
                    }
                    dist[0] *= behind;
                }
                let tail = std::array::from_fn(|k| {
                    self.payouts.iter().skip(k).zip(&dist).map(|(prize, p)| prize * p).sum()
                });
                GridNode { t, weight, tail }
            })
            // Nodes where every contribution underflows only cost time.
            .filter(|node| node.tail.iter().any(|&v| v > 0.0))
            .collect();
    }

    /// Prize equity of every player at the table.
    ///
    /// `stacks` are the stacks after the hand. A player left with nothing is out and gets
    /// the prize for the place they finish in; when several bust together, the one who
    /// started the hand with more chips (`start`) finishes higher and equal stacks share.
    pub fn equities(&self, stacks: &[f64], start: &[f64], out: &mut [f64]) {
        let n = stacks.len();
        debug_assert!(n <= MAX_TABLE && start.len() == n && out.len() == n);
        let mut alive = [0usize; MAX_TABLE];
        let mut num_alive = 0;
        for i in 0..n {
            if stacks[i] > 0.0 {
                alive[num_alive] = i;
                num_alive += 1;
            }
        }
        for i in (0..n).filter(|&i| stacks[i] <= 0.0) {
            let busted = |j: usize| j != i && stacks[j] <= 0.0;
            let better = (0..n).filter(|&j| busted(j) && start[j] > start[i]).count();
            let tied = (0..n).filter(|&j| busted(j) && start[j] == start[i]).count();
            let first = num_alive + self.num_others + better;
            out[i] = (first..=first + tied).map(|p| self.payout(p)).sum::<f64>() / (tied + 1) as f64;
        }
        let alive = &alive[..num_alive];
        if self.grid.is_empty() {
            self.exact(stacks, alive, out);
        } else {
            self.quadrature(stacks, alive, out);
        }
    }

    fn exact(&self, stacks: &[f64], alive: &[usize], out: &mut [f64]) {
        let n = alive.len();
        let mut chips = [0.0; MAX_TABLE];
        for (k, &i) in alive.iter().enumerate() {
            chips[k] = stacks[i];
            out[i] = 0.0;
        }
        let total: f64 = chips[..n].iter().sum();
        // prob[set] = probability that `set` takes the first |set| places, in any order.
        let mut prob = [0.0; 1 << MAX_TABLE];
        let mut used = [0.0; 1 << MAX_TABLE];
        prob[0] = 1.0;
        let paid = self.payouts.len();
        for set in 0..1usize << n {
            let place = set.count_ones() as usize;
            if place >= paid || place == n {
                continue;
            }
            // `used` is a sum of the same values in a fixed order, so the last player standing
            // is handled explicitly instead of relying on `total - used` being exact.
            let scale = if place + 1 == n { 1.0 } else { 1.0 / (total - used[set]) };
            for k in (0..n).filter(|k| set >> k & 1 == 0) {
                let p = if place + 1 == n { prob[set] } else { prob[set] * chips[k] * scale };
                out[alive[k]] += p * self.payouts[place];
                let next = set | 1 << k;
                prob[next] += p;
                used[next] = used[set] + chips[k];
            }
        }
    }

    fn quadrature(&self, stacks: &[f64], alive: &[usize], out: &mut [f64]) {
        let n = alive.len();
        let mut rate = [0.0; MAX_TABLE];
        for (k, &i) in alive.iter().enumerate() {
            rate[k] = stacks[i] * self.rate_scale;
        }
        let mut acc = [0.0; MAX_TABLE];
        for node in &self.grid {
            let mut behind = [0.0; MAX_TABLE];
            for k in 0..n {
                behind[k] = (-rate[k] * node.t).exp();
            }
            // suffix[k][j]: expected prize with j players of 0..=k ahead, averaged over k+1.. .
            let mut suffix = [[0.0; MAX_TABLE + 1]; MAX_TABLE];
            if n > 0 {
                suffix[n - 1][..n].copy_from_slice(&node.tail[..n]);
            }
            for k in (1..n).rev() {
                let q = behind[k];
                for j in 0..k {
                    suffix[k - 1][j] = q * suffix[k][j] + (1.0 - q) * suffix[k][j + 1];
                }
            }
            // prefix[j]: probability that j of the players before k are ahead.
            let mut prefix = [0.0; MAX_TABLE + 1];
            prefix[0] = 1.0;
            for k in 0..n {
                let expected: f64 = (0..=k).map(|j| prefix[j] * suffix[k][j]).sum();
                acc[k] += node.weight * behind[k] * expected;
                let q = behind[k];
                for j in (1..=k + 1).rev() {
                    prefix[j] = prefix[j] * q + prefix[j - 1] * (1.0 - q);
                }
                prefix[0] *= q;
            }
        }
        for (k, &i) in alive.iter().enumerate() {
            out[i] = acc[k] * rate[k];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Direct enumeration of finishing orders.
    fn brute_force(stacks: &[f64], payouts: &[f64]) -> Vec<f64> {
        fn rec(stacks: &[f64], left: &mut Vec<usize>, p: f64, place: usize, payouts: &[f64], eq: &mut [f64]) {
            let total: f64 = left.iter().map(|&i| stacks[i]).sum();
            for k in 0..left.len() {
                let i = left.remove(k);
                let q = p * stacks[i] / total;
                eq[i] += q * payouts.get(place).unwrap_or(&0.0);
                rec(stacks, left, q, place + 1, payouts, eq);
                left.insert(k, i);
            }
        }
        let mut eq = vec![0.0; stacks.len()];
        rec(stacks, &mut (0..stacks.len()).collect(), 1.0, 0, payouts, &mut eq);
        eq
    }

    fn table_equities(icm: &Icm, stacks: &[f64]) -> Vec<f64> {
        let mut out = vec![0.0; stacks.len()];
        icm.equities(stacks, stacks, &mut out);
        out
    }

    #[test]
    fn exact_matches_enumeration() {
        for (stacks, payouts) in [
            (vec![5000.0, 3000.0, 2000.0], vec![50.0, 30.0, 20.0]),
            (vec![1.0, 7.0, 3.5, 20.0, 11.0], vec![100.0, 60.0]),
            (vec![10.0, 900.0, 45.0, 45.0, 1.0, 300.0, 80.0], vec![40.0, 25.0, 15.0, 10.0, 5.0]),
        ] {
            let icm = Icm::new(&payouts, &[], stacks.iter().sum()).unwrap();
            for (a, b) in table_equities(&icm, &stacks).iter().zip(brute_force(&stacks, &payouts)) {
                assert!((a - b).abs() < 1e-10, "{a} vs {b}");
            }
        }
    }

    #[test]
    fn quadrature_matches_enumeration_with_other_tables() {
        let table = [12.0, 55.0, 3.0, 28.0];
        let others = [40.0, 9.0, 21.0, 77.0];
        let payouts = [50.0, 30.0, 18.0, 11.0, 6.0];
        let all: Vec<f64> = table.iter().chain(&others).copied().collect();
        let expect = brute_force(&all, &payouts);
        let icm = Icm::new(&payouts, &others, table.iter().sum()).unwrap();
        for (a, b) in table_equities(&icm, &table).iter().zip(&expect) {
            assert!((a - b).abs() < 1e-9 * b, "{a} vs {b}");
        }
    }

    /// With equal stacks everybody owns the same share, whatever the field size.
    #[test]
    fn large_fields_are_accurate() {
        for field in [50usize, 991, 3991] {
            let payouts: Vec<f64> = (0..field / 6).map(|i| 1000.0 / (i + 1) as f64).collect();
            let icm = Icm::new(&payouts, &vec![100.0; field], 900.0).unwrap();
            let share = payouts.iter().sum::<f64>() / (field + 9) as f64;
            for e in table_equities(&icm, &[100.0; 9]) {
                assert!((e / share - 1.0).abs() < 1e-9, "field {field}: {e} vs {share}");
            }
        }
    }

    /// Paying every place the same makes any stack worth that prize; winner-take-all is linear.
    #[test]
    fn known_prize_structures() {
        let table = [0.02, 40.0, 7.0];
        let others: Vec<f64> = (1..300).map(|i| i as f64).collect();
        let total: f64 = table.iter().chain(&others).sum();
        let flat = Icm::new(&vec![5.0; others.len() + 3], &others, table.iter().sum()).unwrap();
        for e in table_equities(&flat, &table) {
            assert!((e - 5.0).abs() < 1e-8, "{e}");
        }
        let winner = Icm::new(&[1000.0], &others, table.iter().sum()).unwrap();
        for (e, s) in table_equities(&winner, &table).iter().zip(table) {
            assert!((e / (1000.0 * s / total) - 1.0).abs() < 1e-9);
        }
    }

    #[test]
    fn busted_players_get_their_place() {
        let icm = Icm::new(&[50.0, 30.0, 20.0, 10.0], &[], 100.0).unwrap();
        let mut out = [0.0; 4];
        icm.equities(&[100.0, 0.0, 0.0, 0.0], &[40.0, 30.0, 10.0, 20.0], &mut out);
        assert_eq!(out, [50.0, 30.0, 10.0, 20.0]);
        icm.equities(&[50.0, 0.0, 50.0, 0.0], &[40.0, 20.0, 20.0, 20.0], &mut out);
        assert_eq!(out, [40.0, 15.0, 40.0, 15.0]);
    }
}
