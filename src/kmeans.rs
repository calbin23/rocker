//! k-means clustering, vectorised over centroids and parallel over points. Results depend
//! only on the input and the seed, not on the number of threads.

use crate::rng::Rng;
use crate::simd::{F8, LANES};
use rayon::prelude::*;

pub struct Centroids {
    dims: usize,
    count: usize,
    /// `[group][dimension]`, each lane belonging to one of eight centroids.
    groups: Vec<F8>,
}

impl Centroids {
    /// From `count` rows of `dims` values.
    pub fn new(rows: &[f32], dims: usize) -> Centroids {
        let count = rows.len() / dims;
        assert!(count > 0 && count * dims == rows.len());
        let mut groups = Vec::with_capacity(count.div_ceil(LANES) * dims);
        for g in 0..count.div_ceil(LANES) {
            for d in 0..dims {
                // Unused lanes are infinitely far away.
                let lane = |l: usize| rows.get((g * LANES + l) * dims + d).copied().unwrap_or(f32::INFINITY);
                groups.push(F8::from(std::array::from_fn(lane)));
            }
        }
        Centroids { dims, count, groups }
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn rows(&self) -> Vec<f32> {
        let mut rows = vec![0.0; self.count * self.dims];
        for i in 0..self.count {
            for d in 0..self.dims {
                rows[i * self.dims + d] = self.groups[i / LANES * self.dims + d].to_array()[i % LANES];
            }
        }
        rows
    }

    /// Index of the nearest centroid and the squared distance to it.
    #[inline]
    pub fn nearest(&self, point: &[f32]) -> (usize, f32) {
        assert_eq!(point.len(), self.dims);
        let mut best = F8::splat(f32::INFINITY);
        let mut index = F8::zero();
        for (g, group) in self.groups.chunks_exact(self.dims).enumerate() {
            let mut distance = F8::zero();
            for (&c, &x) in group.iter().zip(point) {
                let d = F8::splat(x) - c;
                distance = d.mul_add(d, distance);
            }
            index = (best - distance).if_positive(F8::splat(g as f32), index);
            best = best.min(distance);
        }
        let (best, index) = (best.to_array(), index.to_array());
        let lane = (1..LANES).fold(0, |b, l| if best[l] < best[b] { l } else { b });
        (index[lane] as usize * LANES + lane, best[lane])
    }
}

/// Points are split into this many chunks no matter how many threads there are.
const CHUNKS: usize = 96;

/// Clusters points (rows of `dims` values) into at most `k` groups. The centroids come back
/// ordered by the sum of their coordinates.
pub fn kmeans(points: &[f32], dims: usize, k: usize, max_iterations: usize, seed: u64) -> Centroids {
    let n = points.len() / dims;
    let mut rng = Rng::new(seed, 0x6B6D);
    let mut rows = plus_plus(points, dims, k, &mut rng);
    let k = rows.len() / dims;
    let chunk = n.div_ceil(CHUNKS) * dims;
    let mut last = f64::INFINITY;
    for _ in 0..max_iterations {
        let centroids = Centroids::new(&rows, dims);
        struct Part {
            sums: Vec<f64>,
            counts: Vec<u32>,
            cost: f64,
            /// The point worst represented by its centroid.
            farthest: (f32, usize),
        }
        let parts: Vec<Part> = points
            .par_chunks(chunk)
            .enumerate()
            .map(|(c, part)| {
                let mut p = Part { sums: vec![0.0; k * dims], counts: vec![0; k], cost: 0.0, farthest: (-1.0, 0) };
                for (i, point) in part.chunks_exact(dims).enumerate() {
                    let (nearest, distance) = centroids.nearest(point);
                    p.counts[nearest] += 1;
                    p.cost += distance as f64;
                    if distance > p.farthest.0 {
                        p.farthest = (distance, c * chunk / dims + i);
                    }
                    let sums = &mut p.sums[nearest * dims..][..dims];
                    sums.iter_mut().zip(point).for_each(|(s, &x)| *s += x as f64);
                }
                p
            })
            .collect();
        let mut spare: Vec<(f32, usize)> = parts.iter().map(|p| p.farthest).collect();
        spare.sort_by(|a, b| a.0.total_cmp(&b.0));
        for i in 0..k {
            let count: u32 = parts.iter().map(|p| p.counts[i]).sum();
            let row = &mut rows[i * dims..][..dims];
            if count > 0 {
                for (d, x) in row.iter_mut().enumerate() {
                    *x = (parts.iter().map(|p| p.sums[i * dims + d]).sum::<f64>() / count as f64) as f32;
                }
            } else if let Some((_, point)) = spare.pop() {
                row.copy_from_slice(&points[point * dims..][..dims]);
            }
        }
        let cost: f64 = parts.iter().map(|p| p.cost).sum();
        if cost >= last * 0.9995 {
            break;
        }
        last = cost;
    }
    let mut order: Vec<&[f32]> = rows.chunks_exact(dims).collect();
    let key = |row: &[f32]| row.iter().sum::<f32>();
    order.sort_by(|a, b| key(a).total_cmp(&key(b)));
    Centroids::new(&order.concat(), dims)
}

/// k-means++ seeding: each new centre is drawn with probability proportional to the squared
/// distance from the centres chosen so far.
fn plus_plus(points: &[f32], dims: usize, k: usize, rng: &mut Rng) -> Vec<f32> {
    let n = points.len() / dims;
    let mut centers = points[rng.below(n) * dims..][..dims].to_vec();
    let mut distance = vec![f32::INFINITY; n];
    let chunk = n.div_ceil(CHUNKS);
    while centers.len() < k * dims {
        let newest = &centers[centers.len() - dims..];
        let sums: Vec<f64> = distance
            .par_chunks_mut(chunk)
            .zip(points.par_chunks(chunk * dims))
            .map(|(distance, points)| {
                let mut sum = 0.0;
                for (best, point) in distance.iter_mut().zip(points.chunks_exact(dims)) {
                    let d: f32 = point.iter().zip(newest).map(|(a, b)| (a - b) * (a - b)).sum();
                    *best = best.min(d);
                    sum += *best as f64;
                }
                sum
            })
            .collect();
        let total: f64 = sums.iter().sum();
        if total <= 0.0 {
            break; // fewer distinct points than clusters
        }
        let mut target = rng.uniform64() * total;
        let mut part = 0;
        while part + 1 < sums.len() && target >= sums[part] {
            target -= sums[part];
            part += 1;
        }
        let candidates = &distance[part * chunk..((part + 1) * chunk).min(n)];
        let mut pick = None;
        for (i, &d) in candidates.iter().enumerate().filter(|(_, d)| **d > 0.0) {
            pick = Some(i);
            target -= d as f64;
            if target < 0.0 {
                break;
            }
        }
        let point = part * chunk + pick.expect("chunk has positive distance");
        centers.extend_from_slice(&points[point * dims..][..dims]);
    }
    centers
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovers_separated_clusters() {
        let mut rng = Rng::new(3, 0);
        let mut points = Vec::new();
        for i in 0..5000 {
            let center = (i % 10) as f32;
            points.extend((0..8).map(|d| center * (1.0 + d as f32) + 0.1 * rng.uniform()));
        }
        let c = kmeans(&points, 8, 10, 50, 1);
        assert_eq!(c.len(), 10);
        for (i, p) in points.chunks_exact(8).enumerate() {
            let (cluster, distance) = c.nearest(p);
            assert_eq!(cluster, i % 10, "clusters are ordered by size of their coordinates");
            assert!(distance < 0.1);
        }
        // Rows survive the round trip, and fewer distinct points than clusters is fine.
        assert_eq!(Centroids::new(&c.rows(), 8).rows(), c.rows());
        assert_eq!(kmeans(&[1.0; 8 * 20], 8, 4, 10, 1).len(), 1);
    }
}
