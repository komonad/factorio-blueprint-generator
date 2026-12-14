//! Balanced recursive cuts of the row transport graph. A vertex consumes its
//! full horizontal pitch. Edge weights estimate the cost of crossing a shelf.

use super::Weights;
use std::cmp::Reverse;

struct Graph<'a> {
    edges: Vec<Vec<(usize, i64)>>,
    widths: &'a [i32],
    tie: Vec<u32>,
}

impl Graph<'_> {
    fn split(&self, ids: Vec<usize>, count: usize, groups: &mut Vec<Vec<usize>>) {
        if count == 1 {
            groups.push(ids);
            return;
        }
        let left = count / 2;
        let right = count - left;
        let total: i32 = ids.iter().map(|&i| self.widths[i]).sum();
        let goal = total * left as i32 / count as i32;
        let mut cut = vec![false; self.edges.len()];
        let mut unassigned = vec![false; self.edges.len()];
        for &i in &ids {
            unassigned[i] = true;
        }
        let mut gains = vec![0; self.edges.len()];
        for &i in &ids {
            gains[i] = -self.edges[i]
                .iter()
                .filter(|e| unassigned[e.0])
                .map(|e| e.1)
                .sum::<i64>();
        }
        let mut width = 0;
        let mut used = 0;
        // Grow the first side along strong connections. Every remaining shelf
        // must retain a vertex, including the case of one row per shelf.
        while used < ids.len() - right && (width < goal || used < left) {
            let i = *ids
                .iter()
                .filter(|&&i| unassigned[i])
                .max_by_key(|&&i| {
                    let spill = (width + self.widths[i] - goal).max(0) as i64;
                    (gains[i] - spill * 3, self.tie[i])
                })
                .unwrap();
            unassigned[i] = false;
            cut[i] = true;
            width += self.widths[i];
            used += 1;
            for &(j, cost) in &self.edges[i] {
                gains[j] += 2 * cost;
            }
        }
        // A move changes both the width imbalance and the incident cut edges.
        for _ in 0..ids.len() {
            let Some((gain, _, i, next)) = ids
                .iter()
                .filter_map(|&i| {
                    if cut[i] && used == left || !cut[i] && ids.len() - used == right {
                        return None;
                    }
                    let sign = if cut[i] { -1 } else { 1 };
                    let next = width + sign * self.widths[i];
                    let balance = (width - goal).abs() - (next - goal).abs();
                    Some((
                        gains[i] * i64::from(sign) + 2 * i64::from(balance),
                        Reverse(self.tie[i]),
                        i,
                        next,
                    ))
                })
                .max()
            else {
                break;
            };
            if gain <= 0 {
                break;
            }
            cut[i] = !cut[i];
            let sign = if cut[i] {
                used += 1;
                1
            } else {
                used -= 1;
                -1
            };
            width = next;
            for &(j, cost) in &self.edges[i] {
                gains[j] += sign * 2 * cost;
            }
        }
        let (a, b) = ids.into_iter().partition(|&i| cut[i]);
        self.split(a, left, groups);
        self.split(b, right, groups);
    }
}

pub(super) fn groups(
    weights: &Weights,
    widths: &[i32],
    count: usize,
    seed: u32,
) -> Vec<Vec<usize>> {
    let mut edges = vec![Vec::new(); widths.len()];
    for &(a, b, _, _, cost) in &weights.costs {
        if a != b {
            edges[a].push((b, cost));
            edges[b].push((a, cost));
        }
    }
    let tie = (0..widths.len())
        .map(|i| {
            (i as u32)
                .wrapping_add(seed)
                .wrapping_mul(0x9e3779b9)
                .rotate_left(seed % 31)
        })
        .collect();
    let graph = Graph { edges, widths, tie };
    let mut rows = Vec::with_capacity(count);
    graph.split((0..widths.len()).collect(), count, &mut rows);
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::P;
    #[test]
    fn rows_keep_strong_links_and_cover_each_vertex_once() {
        let w = Weights {
            raw: vec![],
            goal: vec![],
            costs: (0..4).map(|i| (i, i + 4, P(0, 0), P(0, 0), 40)).collect(),
        };
        let widths = [5; 8];
        for n in 1..=widths.len() {
            let parts = groups(&w, &widths, n, 42);
            assert_eq!(parts.len(), n);
            assert!(parts.iter().all(|p| !p.is_empty()));
            if n == 4 {
                assert!(parts.iter().all(|p| p.len() == 2 && p[0] + 4 == p[1]));
            }
            let mut all = parts.into_iter().flatten().collect::<Vec<_>>();
            all.sort_unstable();
            assert_eq!(all, (0..widths.len()).collect::<Vec<_>>());
        }
    }
}
