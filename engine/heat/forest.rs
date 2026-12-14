//! A self-fueled network has a permanent startup path. Optimize only the
//! branches outside this backbone, with one movable contact per cold device.
use super::{crossings, sources};
use crate::board::*;
use crate::catalog::data;
use crate::plan::Answer;
use serde_json::json;
use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap};

#[path = "forest/branches.rs"]
mod branches;

#[derive(Default)]
struct Tile {
    edges: Vec<usize>,
    hits: Vec<usize>,
    socket: bool,
    fixed: bool,
}

struct Demand {
    sites: Vec<usize>,
    span: Vec<usize>,
}

struct Grid {
    tiles: Vec<Tile>,
    groups: Vec<Demand>,
    devices: usize,
    sockets: Vec<usize>,
    lower: Vec<usize>,
    limit: usize,
}

#[derive(Clone)]
struct Forest {
    depth: Vec<usize>,
    cover: Vec<usize>,
}

// Candidate reconnections reuse the queue and generation stamps. The path
// contains every changed depth, including shorter routes on existing pipes.
struct Growth {
    queue: BinaryHeap<Reverse<(usize, usize, usize)>>,
    seen: Vec<usize>,
    prev: Vec<usize>,
    epoch: usize,
    path: Vec<usize>,
}

impl Growth {
    fn new(n: usize) -> Self {
        Self {
            queue: BinaryHeap::new(),
            seen: vec![0; n],
            prev: vec![0; n],
            epoch: 0,
            path: Vec::new(),
        }
    }
}

impl Grid {
    fn build(b: &Board, base: &Board, size: P) -> (Self, Forest) {
        let (ports, mut hot) = sources(b);
        let width = size.0;
        let n = size.area() as usize;
        let (lo, hi) = b.bounds();
        let mut tiles: Vec<Tile> = (0..n).map(|_| Tile::default()).collect();
        let mut old = vec![false; n];
        for e in &b.entities {
            if e.name == HEAT {
                old[e.pos.index(width)] = true;
            }
        }
        for e in &base.entities {
            if e.name == HEAT {
                tiles[e.pos.index(width)].fixed = true;
                hot.insert(e.pos);
            }
        }
        let free = |p: P| {
            p.0 > 0
                && p.0 < width - 1
                && (p - lo).inside(hi - lo)
                && (old[p.index(width)]
                    || (!b.occ.contains_key(&p) && !b.heat_clearance.contains(&p)))
        };
        let mut sockets = Vec::new();
        for p in rect(lo, hi).filter(|&p| free(p)) {
            let i = p.index(width);
            if ports.contains(&p) {
                tiles[i].socket = true;
                sockets.push(i);
            }
            tiles[i].edges = p
                .neighbors()
                .into_iter()
                .filter(|&q| free(q))
                .map(|q| q.index(width))
                .collect();
        }
        let mut groups = Vec::new();
        let mut add = |cells: Vec<P>, span: &[P]| {
            if cells.iter().any(|p| hot.contains(p)) {
                return false;
            }
            let sites: Vec<_> = cells
                .into_iter()
                .filter(|&p| free(p) && !span.contains(&p))
                .map(|p| p.index(width))
                .collect();
            let span = span
                .iter()
                .filter(|&&p| free(p))
                .map(|p| p.index(width))
                .collect::<Vec<_>>();
            for &i in sites.iter().chain(&span) {
                tiles[i].hits.push(groups.len());
            }
            groups.push(Demand { sites, span });
            true
        };
        let rates = &data().heat_watts;
        let mut devices = 0;
        for e in &b.entities {
            if rates.get(&e.name).is_some_and(|&w| w > 0.) {
                devices += usize::from(add(e.contact().collect(), &[]));
            }
        }
        // An exposed span becomes a row of individual belts. A real branch
        // crossing any tile of that span satisfies every conditional contact.
        for t in &b.tunnels {
            if t.layer == 3
                || t.inside()
                    .any(|p| hot.contains(&p) || b.get(p).is_some_and(|e| e.name != HEAT))
            {
                continue;
            }
            if t.inside()
                .chain([t.a, t.b])
                .any(|p| crossings::sidefeed(b, p, t.d))
            {
                add(t.inside().collect(), &[]);
            } else {
                let span = t.inside().collect::<Vec<_>>();
                for &p in &span {
                    add(square(p, 3).collect(), &span);
                }
            }
        }
        let mut grid = Self {
            tiles,
            groups,
            devices,
            sockets,
            lower: Vec::new(),
            limit: usize::MAX,
        };
        grid.lower = grid.distances(&vec![true; n]);
        let initial = grid.connected(&old);
        grid.limit = initial.depth.iter().copied().max().unwrap_or(0);
        (grid, initial)
    }

    fn distances(&self, active: &[bool]) -> Vec<usize> {
        let mut d = vec![0; self.tiles.len()];
        let mut q = Vec::new();
        for &i in &self.sockets {
            if active[i] {
                d[i] = 1;
                q.push(i);
            }
        }
        let mut idx = 0;
        while idx < q.len() {
            let i = q[idx];
            idx += 1;
            for &j in &self.tiles[i].edges {
                if active[j] && d[j] == 0 {
                    d[j] = d[i] + 1;
                    q.push(j);
                }
            }
        }
        d
    }

    fn connected(&self, active: &[bool]) -> Forest {
        let depth = self.distances(active);
        let mut cover = vec![0; self.groups.len()];
        for (i, &d) in depth.iter().enumerate() {
            if d > 0 {
                for &g in &self.tiles[i].hits {
                    cover[g] += 1;
                }
            }
        }
        Forest { depth, cover }
    }

    fn order(&self, narrow: bool) -> Vec<usize> {
        let mut order: Vec<_> = (0..self.groups.len()).collect();
        order.sort_unstable_by_key(|&id| {
            let g = &self.groups[id].sites;
            let d = g
                .iter()
                .map(|&i| self.lower[i])
                .filter(|&d| d > 0)
                .min()
                .unwrap_or(0);
            (
                id >= self.devices,
                if narrow { g.len() } else { 0 },
                Reverse(d),
                g.len(),
                id,
            )
        });
        order
    }

    // Reverse Dijkstra from all usable contacts. A branch can terminate at
    // any live pipe or unused tower socket. Its endpoint pays for the full
    // root distance, so reuse does not encourage unbounded detours.
    fn grow(
        &self,
        mut f: Forest,
        order: &[usize],
        depth_cost: usize,
        reward: usize,
    ) -> Option<Forest> {
        self.extend(
            &mut f,
            order,
            depth_cost,
            reward,
            &mut Growth::new(self.tiles.len()),
        )?;
        Some(f)
    }

    fn extend(
        &self,
        f: &mut Forest,
        order: &[usize],
        depth_cost: usize,
        reward: usize,
        scratch: &mut Growth,
    ) -> Option<usize> {
        let Growth {
            queue,
            seen,
            prev,
            epoch,
            path,
        } = scratch;
        path.clear();
        let mut added = 0;
        for &g in order {
            if f.cover[g] > 0 {
                continue;
            }
            let group = &self.groups[g];
            let mut best = None;
            // Search outside a clear span first. An interior crossing is an
            // alternative only if a new surface belt cannot be heated.
            for (attempt, sites) in [&group.sites, &group.span].into_iter().enumerate() {
                *epoch += 1;
                let number = *epoch;
                let mut push = |i: usize,
                                parent: usize,
                                cost: usize,
                                hops: usize,
                                queue: &mut BinaryHeap<_>| {
                    if seen[i] == number
                        || (attempt == 0 && group.span.contains(&i))
                        || self.lower[i] == 0
                        || self.lower[i] + hops > self.limit
                    {
                        return;
                    }
                    seen[i] = number;
                    prev[i] = parent;
                    let extra = self.tiles[i]
                        .hits
                        .iter()
                        .filter(|&&k| k < self.devices && f.cover[k] == 0)
                        .count();
                    let price = 16 + depth_cost - (extra * reward).min(14);
                    queue.push(Reverse((cost + price, hops + 1, i)));
                };
                for &i in sites {
                    push(i, i, 0, 0, queue);
                }
                while let Some(Reverse((cost, hops, i))) = queue.pop() {
                    if best.is_some_and(|(v, _, _)| cost > v) {
                        break;
                    }
                    let tile = &self.tiles[i];
                    let mut d = if tile.socket { 0 } else { usize::MAX };
                    for &j in &tile.edges {
                        if f.depth[j] > 0 {
                            d = d.min(f.depth[j]);
                        } else {
                            push(j, i, cost, hops, queue);
                        }
                    }
                    if d <= self.limit - hops {
                        let alt = (cost + d * depth_cost, d, i);
                        if best.is_none_or(|v| alt < v) {
                            best = Some(alt);
                        }
                    }
                }
                queue.clear();
                if best.is_some() {
                    break;
                }
            }
            let (_, mut d, mut i) = best?;
            let mut cursor = path.len();
            loop {
                d += 1;
                f.depth[i] = d;
                added += 1;
                for &k in &self.tiles[i].hits {
                    f.cover[k] += 1;
                }
                path.push(i);
                if prev[i] == i {
                    break;
                }
                i = prev[i];
            }
            // A new path can shorten the distance of a pre-existing limb.
            while cursor < path.len() {
                let i = path[cursor];
                cursor += 1;
                for &j in &self.tiles[i].edges {
                    if f.depth[j] > f.depth[i] + 1 {
                        f.depth[j] = f.depth[i] + 1;
                        path.push(j);
                    }
                }
            }
        }
        Some(added)
    }

    fn prune(&self, f: &mut Forest) {
        let mut order = (0..self.tiles.len())
            .filter(|&i| f.depth[i] > 0 && !self.tiles[i].fixed)
            .collect::<Vec<_>>();
        order.sort_unstable_by_key(|&i| Reverse((f.depth[i], i)));
        for &i in &order {
            self.remove_redundant(f, i);
        }
    }

    fn remove_redundant(&self, f: &mut Forest, i: usize) -> bool {
        let tile = &self.tiles[i];
        if tile.hits.iter().any(|&k| f.cover[k] < 2) {
            return false;
        }
        let needed = tile.edges.iter().any(|&j| {
            f.depth[j] > f.depth[i]
                && !self.tiles[j]
                    .edges
                    .iter()
                    .any(|&k| k != i && f.depth[k] > 0 && f.depth[k] < f.depth[j])
        });
        if needed {
            return false;
        }
        f.depth[i] = 0;
        for &k in &tile.hits {
            f.cover[k] -= 1;
        }
        true
    }

    // Maximal unbranched paths have no mandatory internal junctions.
    // Their endpoints may still be served through a different contact.
    fn segments(&self, f: &Forest) -> Vec<Vec<usize>> {
        let mut seen = vec![false; self.tiles.len()];
        for (i, t) in self.tiles.iter().enumerate() {
            seen[i] = t.fixed
                || f.depth[i] == 0
                || t.edges.iter().filter(|&&j| f.depth[j] > 0).count() + usize::from(t.socket) > 2;
        }
        let mut segments = Vec::new();
        for i in 0..seen.len() {
            if seen[i] {
                continue;
            }
            let mut path = vec![i];
            seen[i] = true;
            let mut cursor = 0;
            while cursor < path.len() {
                for &j in &self.tiles[path[cursor]].edges {
                    if !seen[j] {
                        seen[j] = true;
                        path.push(j);
                    }
                }
                cursor += 1;
            }
            if path.len() >= 3 {
                segments.push(path);
            }
        }
        segments.sort_by_key(|p| Reverse(p.len()));
        segments
    }

    // Remove a section and all newly orphaned limbs, then regrow only
    // uncovered contacts. Bound work independently of the device count.
    fn reconnect(&self, mut best: Forest) -> Forest {
        let order = self.order(false);
        let mut score = best.score();

        for cost in [1, 4] {
            for path in self.segments(&best).into_iter().take(24) {
                let mut active = best.depth.iter().map(|&d| d > 0).collect::<Vec<_>>();
                for &i in &path {
                    active[i] = false;
                }
                let mut seed = self.connected(&active);
                self.prune(&mut seed);
                if let Some(mut f) = self.grow(seed, &order, cost, 8) {
                    self.prune(&mut f);
                    let value = f.score();
                    if value < score
                        && value.1 <= score.1
                        && value.2 <= self.limit
                        && !f.cover.contains(&0)
                    {
                        best = f;
                        score = value;
                    }
                }
            }
        }
        best
    }

    fn optimize(&self, mut best: Forest) -> Forest {
        self.prune(&mut best);
        let mut score = best.score();
        let mut consider = |mut f: Forest| {
            self.prune(&mut f);
            let value = f.score();
            if value < score && value.1 <= score.1 && !f.cover.contains(&0) {
                best = f;
                score = value;
            }
        };
        let start = self.connected(&self.tiles.iter().map(|t| t.fixed).collect::<Vec<_>>());
        if self
            .tiles
            .iter()
            .enumerate()
            .any(|(i, t)| t.fixed && start.depth[i] == 0)
        {
            return best;
        }
        for (narrow, reward) in [(false, 3), (false, 8), (true, 8)] {
            let order = self.order(narrow);
            for cost in [1, 4, 7] {
                if let Some(f) = self.grow(start.clone(), &order, cost, reward) {
                    consider(f);
                }
            }
        }
        self.reconnect(best)
    }

    // Replacing outer pipes can shrink the footprint. Recompute feasible
    // distances within the remaining rectangle before shortening branches.
    fn confine(&mut self, b: &Board, size: P, best: &Forest) {
        let point = |i: usize| P(i as i32 % size.0, i as i32 / size.0);
        let occupied = b
            .occ
            .iter()
            .filter(|&(_, &id)| b.entities[id].name != HEAT)
            .map(|(&p, _)| p);
        let pipes = best
            .depth
            .iter()
            .enumerate()
            .filter(|&(_, &d)| d != 0)
            .map(|(i, _)| point(i));
        let (mut lo, mut hi) = (size, P(0, 0));
        for p in occupied.chain(pipes) {
            lo.0 = lo.0.min(p.0);
            lo.1 = lo.1.min(p.1);
            hi.0 = hi.0.max(p.0 + 1);
            hi.1 = hi.1.max(p.1 + 1);
        }
        let active = (0..self.tiles.len())
            .map(|i| (point(i) - lo).inside(hi - lo))
            .collect::<Vec<_>>();
        self.lower = self.distances(&active);
    }
}

impl Forest {
    fn score(&self) -> (usize, usize, usize, usize) {
        let count = self.depth.iter().filter(|&&d| d > 0).count();
        let sum = self.depth.iter().sum::<usize>();
        let peak = *self.depth.iter().max().unwrap();
        (count + 2 * peak + sum / 400, count, peak, sum)
    }
}

pub(super) fn refine(b: &mut Board, base: &Board, size: P) -> Answer<()> {
    let (mut grid, initial) = Grid::build(b, base, size);
    let best = grid.optimize(initial);
    grid.confine(b, size, &best);
    let best = grid.polish(best);
    let mut remove = BTreeSet::new();
    for (i, &d) in best.depth.iter().enumerate() {
        let p = P(i as i32 % size.0, i as i32 / size.0);
        if d == 0 && b.get(p).is_some_and(|e| e.name == HEAT) {
            remove.insert(p);
        } else if d > 0 && b.get(p).is_none() {
            b.add(HEAT, p, N, json!({}))?;
        }
    }
    crossings::remove(b, &remove);
    b.open_spans()
}

#[cfg(test)]
#[path = "forest_tests.rs"]
mod tests;
