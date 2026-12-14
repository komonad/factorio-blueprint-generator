use super::{Demand, Forest, Grid, Growth};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

impl Demand {
    fn nearest(&self, depth: &[usize]) -> usize {
        self.sites
            .iter()
            .chain(&self.span)
            .map(|&i| depth[i])
            .filter(|&d| d != 0)
            .min()
            .unwrap_or(0)
    }
}

impl Grid {
    // Descendants can lose their only shortest path when a junction is cut.
    // Remove the whole downstream cone and its private stem, leaving all
    // distances outside the cut valid. Fixed startup routes are indivisible.
    fn branch(&self, f: &Forest, root: usize, cut: &mut Vec<usize>, seen: &mut [usize]) -> bool {
        let d = f.depth[root];
        if d == 0
            || self.tiles[root]
                .edges
                .iter()
                .filter(|&&i| f.depth[i] > d)
                .count()
                == 1
        {
            return false;
        }
        cut.clear();
        cut.push(root);
        seen[root] = root;
        let mut cursor = 0;
        while cursor < cut.len() {
            let i = cut[cursor];
            cursor += 1;
            for &j in &self.tiles[i].edges {
                if f.depth[j] > f.depth[i] && seen[j] != root {
                    if self.tiles[j].fixed || cut.len() >= self.limit {
                        return false;
                    }
                    seen[j] = root;
                    cut.push(j);
                }
            }
        }
        let mut i = root;
        while !self.tiles[i].socket && cut.len() < self.limit {
            let Some(&j) = self.tiles[i]
                .edges
                .iter()
                .find(|&&j| f.depth[j] > 0 && f.depth[j] < f.depth[i])
            else {
                break;
            };
            if self.tiles[j].fixed
                || self.tiles[j]
                    .edges
                    .iter()
                    .any(|&k| k != i && f.depth[k] > f.depth[j])
            {
                break;
            }
            cut.push(j);
            i = j;
        }
        true
    }

    fn rewire(&self, mut f: Forest, reward: usize) -> Forest {
        let mut rank = vec![0; self.groups.len()];
        for (i, k) in self.order(false).into_iter().enumerate() {
            rank[k] = i;
        }
        let mut roots = (0..self.tiles.len())
            .filter(|&i| f.depth[i] > 0 && !self.tiles[i].fixed)
            .collect::<Vec<_>>();
        roots.sort_unstable_by_key(|&i| Reverse((f.depth[i], i)));
        let mut cut = Vec::new();
        let mut lost = Vec::new();
        // Each root occurs only once, so its tile index is a visit stamp.
        let mut seen = vec![usize::MAX; self.tiles.len()];
        let mut score = f.score();
        let mut work = Growth::new(self.tiles.len());
        let mut pending = BinaryHeap::new();
        let mut queued = vec![usize::MAX; self.tiles.len()];
        let mut alt = f.clone();
        for i in roots {
            if !self.branch(&f, i, &mut cut, &mut seen) {
                continue;
            }
            lost.clear();
            for &j in &cut {
                alt.depth[j] = 0;
                for &k in &self.tiles[j].hits {
                    alt.cover[k] -= 1;
                    if alt.cover[k] == 0 {
                        lost.push(k);
                    }
                }
            }
            lost.sort_unstable_by_key(|&k| rank[k]);
            let mut removed = cut.len();
            let added = self.extend(&mut alt, &lost, 1, reward, &mut work);
            cut.extend(&work.path);
            if let Some(added) = added {
                if cut.iter().all(|&j| alt.depth[j] == f.depth[j]) {
                    continue;
                }
                // Only competing contacts and shortest-path witnesses up to
                // two hops away can initially become redundant.
                let mut push = |j: usize| {
                    if queued[j] != i && alt.depth[j] > 0 && !self.tiles[j].fixed {
                        queued[j] = i;
                        pending.push((alt.depth[j], j));
                    }
                };
                for &j in &cut {
                    if alt.depth[j] == f.depth[j] {
                        continue;
                    }
                    push(j);
                    let tile = &self.tiles[j];
                    for &n in &tile.edges {
                        push(n);
                        for &p in &self.tiles[n].edges {
                            push(p);
                        }
                    }
                    for &g in &tile.hits {
                        for &k in self.groups[g].sites.iter().chain(&self.groups[g].span) {
                            push(k);
                        }
                    }
                }
                while let Some((_, j)) = pending.pop() {
                    if !self.remove_redundant(&mut alt, j) {
                        continue;
                    }
                    removed += 1;
                    cut.push(j);
                    for &k in &self.tiles[j].edges {
                        if queued[k] != i && alt.depth[k] > 0 && !self.tiles[k].fixed {
                            queued[k] = i;
                            pending.push((alt.depth[k], k));
                        }
                    }
                }
                // Moving a long branch closer without saving pipes can draw
                // heat away from another cold terminal on the same source.
                // Shortcuts with no pipe savings use a shared depth budget.
                if added < removed {
                    let next = alt.score();
                    debug_assert_eq!(next.1 + removed, score.1 + added);
                    if next.2 <= score.2 && next < score {
                        score = next;
                        std::mem::swap(&mut f, &mut alt);
                    }
                }
            }
            // Restore just the edited cone and its affected contact counts.
            // A rejected partial regrowth can have changed live depths too.
            for &j in &cut {
                alt.depth[j] = f.depth[j];
                for &k in &self.tiles[j].hits {
                    alt.cover[k] = f.cover[k];
                }
            }
        }
        f
    }

    // Reach a contact within a depth budget. A shorter route can pass through
    // a live pipe without terminating there. Queue order minimizes added tiles,
    // and only a strictly shorter prefix may revisit a previously settled tile.
    pub(super) fn bridge(&self, f: &Forest, group: &Demand, limit: usize) -> Option<Vec<usize>> {
        let mut hops = vec![usize::MAX; self.tiles.len()];
        let mut links = Vec::new();
        let mut queue = BinaryHeap::new();
        let visit = |i: usize, d: usize, cost: usize, parent: usize, q: &mut BinaryHeap<_>| {
            if self.lower[i] > 0 && self.lower[i] + d <= limit {
                q.push(Reverse((cost + usize::from(f.depth[i] == 0), d, i, parent)));
            }
        };
        for &i in group.sites.iter().chain(&group.span) {
            visit(i, 0, 0, usize::MAX, &mut queue);
        }
        while let Some(Reverse((cost, d, i, parent))) = queue.pop() {
            if hops[i] <= d {
                continue;
            }
            hops[i] = d;
            let id = links.len();
            links.push((i, parent));
            if self.tiles[i].socket || (f.depth[i] > 0 && f.depth[i] + d <= limit) {
                let mut path = Vec::new();
                let mut next = id;
                while next != usize::MAX {
                    let (tile, prev) = links[next];
                    if f.depth[tile] == 0 {
                        path.push(tile);
                    }
                    next = prev;
                }
                return Some(path);
            }
            for &j in &self.tiles[i].edges {
                if hops[j] > d + 1 {
                    visit(j, d + 1, cost, id, &mut queue);
                }
            }
        }
        None
    }

    pub(super) fn polish(&mut self, base: Forest) -> Forest {
        let (_, count, peak, base_sum) = base.score();
        if peak == 0
            || base.cover.contains(&0)
            || self
                .tiles
                .iter()
                .enumerate()
                .any(|(i, t)| t.fixed && base.depth[i] == 0)
        {
            return base;
        }
        // At a common source temperature the pipe term in startup_gradient
        // scales with sum(peak - depth). A shallower branch heats earlier
        // and can compete with the remaining cold ends for the same supply.
        let fits = |f: &Forest| {
            let (_, n, d, sum) = f.score();
            n <= count && d <= peak && n * peak - sum <= count * peak - base_sum
        };
        let mut best = base;
        for reward in [8, 3] {
            self.limit = best.score().2;
            let alt = self.rewire(best.clone(), reward);
            if fits(&alt) {
                best = alt;
            }
        }
        let hi = best.score().2;
        let lower = self
            .groups
            .iter()
            .map(|g| g.nearest(&self.lower))
            .max()
            .unwrap_or(0);
        let limit = (hi + lower) / 2;
        if limit < hi {
            let mut alt = best.clone();
            let mut order = self
                .groups
                .iter()
                .filter(|g| g.nearest(&alt.depth) > limit)
                .collect::<Vec<_>>();
            order.sort_by_key(|g| Reverse(g.nearest(&self.lower)));
            for g in order {
                if g.nearest(&alt.depth) <= limit {
                    continue;
                }
                let Some(path) = self.bridge(&alt, g, limit) else {
                    continue;
                };
                let mut active = alt.depth.iter().map(|&d| d > 0).collect::<Vec<_>>();
                for i in path {
                    active[i] = true;
                }
                alt = self.connected(&active);
            }
            self.prune(&mut alt);
            if alt.score().2 <= limit {
                self.limit = limit;
                let improved = self.rewire(alt, 8);
                // Value an extra pipe at the mean temperature drop along
                // a full-length branch when comparing two feasible forests.
                let merit = |f: &Forest| {
                    let (_, n, d, sum) = f.score();
                    n * d - sum + n * limit / 2
                };
                if fits(&improved) && merit(&improved) < merit(&best) {
                    best = improved;
                }
            }
        }
        best
    }
}
