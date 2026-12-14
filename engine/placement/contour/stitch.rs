//! An optional shared-beacon contact is an upper bound on the distance
//! between two strip tops. Activating it adds one reverse difference arc.

use super::Strip;
use std::cmp::Reverse;
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone, Copy)]
struct Contact {
    above: usize,
    below: usize,
    limit: i32,
    reward: i64,
}

struct Search<'a> {
    edges: Vec<Vec<(usize, i32)>>,
    upper: &'a [i32],
    contacts: &'a [Contact],
    best: Vec<i32>,
    score: i64,
    remaining: usize,
}

impl Search<'_> {
    fn tighten(&self, lower: &[i32], start: usize) -> Option<Vec<i32>> {
        let mut result = lower.to_vec();
        let mut queue = VecDeque::from([start]);
        let mut pending = vec![false; result.len()];
        let mut hops = vec![0usize; result.len()];
        while let Some(i) = queue.pop_front() {
            pending[i] = false;
            for &(j, delta) in &self.edges[i] {
                let next = result[i] + delta;
                if next <= result[j] {
                    continue;
                }
                hops[j] = hops[i] + 1;
                if next > self.upper[j] || hops[j] >= result.len() {
                    return None;
                }
                result[j] = next;
                if !pending[j] {
                    pending[j] = true;
                    queue.push_back(j);
                }
            }
        }
        Some(result)
    }

    fn record(&mut self, y: &[i32]) {
        let gain = self
            .contacts
            .iter()
            .filter(|c| y[c.below] - y[c.above] <= c.limit)
            .map(|c| c.reward)
            .sum::<i64>();
        let score = gain - 6 * y.iter().map(|&v| v as i64).sum::<i64>();
        if self.score < score {
            self.score = score;
            self.best.copy_from_slice(y);
        }
    }

    fn visit(&mut self, i: usize, y: &[i32], bound: i64) {
        if self.remaining == 0 || bound - 6 * y.iter().map(|&v| v as i64).sum::<i64>() <= self.score
        {
            return;
        }
        self.remaining -= 1;
        self.record(y);
        if i == self.contacts.len() {
            return;
        }
        let c = self.contacts[i];
        // Only a bounded frontier is branched. Every incumbent is already
        // feasible for all physical clearances, even when the search stops.
        if i >= 96 {
            return;
        }
        for active in [true, false] {
            let (u, v, d) = if active {
                (c.below, c.above, -c.limit)
            } else {
                (c.above, c.below, c.limit + 1)
            };
            if y[u] + d > self.upper[v] {
                continue;
            }
            let ceiling = bound - if active { 0 } else { c.reward };
            self.edges[u].push((v, d));
            if y[u] + d <= y[v] {
                self.visit(i + 1, y, ceiling);
            } else if let Some(next) = self.tighten(y, u) {
                self.visit(i + 1, &next, ceiling);
            }
            self.edges[u].pop();
        }
    }
}

pub(super) fn optimize(
    profiles: &[Strip],
    arcs: &[(usize, usize, i32)],
    lower: &mut [i32],
    upper: &[i32],
) {
    let mut edges = vec![Vec::new(); profiles.len()];
    let mut contacts = Vec::new();
    for &(a, b, gap) in arcs {
        edges[a].push((b, gap));
        let low = (lower[b] - upper[a]).max(gap);
        let high = upper[b] - lower[a];
        if low >= high {
            continue;
        }
        let mut gains = BTreeMap::<i32, i64>::new();
        for u in &profiles[a].zones {
            for v in &profiles[b].zones {
                let overlap = u.right.min(v.right) - u.left.max(v.left) + 1;
                let limit = u.bottom - v.top;
                if overlap >= 2 && (low..high).contains(&limit) {
                    *gains.entry(limit).or_default() += overlap.min(6) as i64 * 1000;
                }
            }
        }
        contacts.extend(gains.into_iter().map(|(limit, reward)| Contact {
            above: a,
            below: b,
            limit,
            reward,
        }));
    }
    if contacts.is_empty() {
        return;
    }
    contacts.sort_by_key(|c| Reverse(c.reward));
    let ceiling = contacts.iter().map(|c| c.reward).sum();
    let mut search = Search {
        edges,
        contacts: &contacts,
        upper,
        best: lower.to_vec(),
        score: i64::MIN,
        remaining: 8192,
    };
    search.visit(0, lower, ceiling);
    lower.copy_from_slice(&search.best);
}

#[cfg(test)]
mod tests {
    use super::super::{Profile, Window};
    use super::*;
    #[test]
    fn shifts_upper_row_without_changing_the_lower_outline() {
        let row = |x| Strip {
            left: x,
            right: x + 3,
            top: 0,
            bottom: 2,
            profile: Profile::new(),
            zones: vec![Window {
                left: x - 4,
                right: x + 6,
                top: -4,
                bottom: 6,
            }],
        };
        let mut y = [0, 0, 12];
        optimize(
            &[row(0), row(16), row(1)],
            &[(0, 2, 6), (1, 2, 12)],
            &mut y,
            &[6, 0, 12],
        );
        assert_eq!(y, [2, 0, 12]);
    }
}
