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
    reward: i128,
}

struct Search<'a> {
    edges: Vec<Vec<(usize, i32)>>,
    upper: &'a [i32],
    contacts: &'a [Contact],
    best: Vec<i32>,
    score: i128,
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
            .sum::<i128>();
        let score = gain - 6 * y.iter().map(|&v| v as i128).sum::<i128>();
        if self.score < score {
            self.score = score;
            self.best.copy_from_slice(y);
        }
    }

    fn visit(&mut self, i: usize, y: &[i32], bound: i128) {
        if self.remaining == 0
            || bound - 6 * y.iter().map(|&v| v as i128).sum::<i128>() <= self.score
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
    align_rows: bool,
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
        let mut gains = BTreeMap::<i32, i128>::new();
        for u in &profiles[a].zones {
            for v in &profiles[b].zones {
                let overlap = u.right.min(v.right) - u.left.max(v.left) + 1;
                let limit = u.bottom - v.top;
                if overlap >= 2 && (low..high).contains(&limit) {
                    *gains.entry(limit).or_default() += overlap.min(6) as i128 * 1000;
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
    if align_rows {
        // Preserve shared coverage first. With that fixed, an alignment
        // outweighs every possible displacement inside the current outline.
        let slack = upper
            .iter()
            .zip(lower.iter())
            .map(|(hi, lo)| i128::from(hi - lo))
            .sum::<i128>();
        let step = 6 * slack + 1;
        let mut matches = Vec::new();
        for (a, u) in profiles.iter().enumerate() {
            for (b, v) in profiles.iter().enumerate().skip(a + 1) {
                if u.left <= v.right && v.left <= u.right {
                    continue;
                }
                let low = lower[b] - upper[a];
                let high = upper[b] - lower[a];
                if low == high {
                    continue;
                }
                for (&(op, y), &count) in &u.rows {
                    for (&(_, z), &other) in v.rows.range((op, y - high)..=(op, y - low)) {
                        // The two inequalities both hold only at equality.
                        // An inequality guaranteed by the bounds is constant.
                        let limit = y - z;
                        let reward = i128::from(count.min(other)) * step;
                        if limit < high {
                            matches.push(Contact {
                                above: a,
                                below: b,
                                limit,
                                reward,
                            });
                        }
                        if limit > low {
                            matches.push(Contact {
                                above: b,
                                below: a,
                                limit: -limit,
                                reward,
                            });
                        }
                    }
                }
            }
        }
        let scale = step + matches.iter().map(|c| c.reward).sum::<i128>();
        for c in &mut contacts {
            c.reward = c.reward / 1000 * scale;
        }
        contacts.extend(matches);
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
        score: i128::MIN,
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
            rows: BTreeMap::new(),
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
            true,
        );
        assert_eq!(y, [2, 0, 12]);
    }

    fn shelf(x: i32, op: usize, center: i32) -> Strip {
        Strip {
            left: x,
            right: x + 5,
            top: 0,
            bottom: 6,
            profile: Profile::new(),
            zones: vec![],
            rows: BTreeMap::from([((op, center), 3)]),
        }
    }

    #[test]
    fn matches_machine_centers_in_separate_strips_only_when_the_clearance_allows_it() {
        let strips = [shelf(0, 1, 2), shelf(12, 1, 3), shelf(0, 2, 3)];
        let mut y = [0, 1, 9];
        optimize(&strips, &[(0, 2, 7)], &mut y, &[2, 1, 9], true);
        assert_eq!(y, [2, 1, 9]);
        let mut y = [0, 1, 9];
        optimize(&strips, &[(0, 2, 8)], &mut y, &[1, 1, 9], true);
        assert_eq!(y, [0, 1, 9]);
        let mut y = [0, 1, 9];
        optimize(&strips, &[(0, 2, 7)], &mut y, &[2, 1, 9], false);
        assert_eq!(y, [0, 1, 9]);
    }

    #[test]
    fn shared_pads_take_precedence_over_center_alignment() {
        let mut strips = [shelf(0, 1, 2), shelf(12, 1, 2), shelf(0, 2, 2)];
        strips[0].zones.push(Window {
            left: 0,
            right: 4,
            top: -4,
            bottom: 7,
        });
        strips[2].zones.push(Window {
            left: 0,
            right: 4,
            top: -3,
            bottom: 7,
        });
        let mut y = [0, 1, 12];
        optimize(&strips, &[(0, 2, 10)], &mut y, &[2, 1, 12], true);
        assert_eq!(y, [2, 1, 12]);
    }
}
