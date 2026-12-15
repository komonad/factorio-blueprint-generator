//! Bounded beam over placements. At each step enumerate every tangential
//! translation of a contacting face; anchors on disconnected components
//! start on the current bounding box.
use super::*;
use std::cmp::Reverse;

#[derive(Clone, Copy, Default)]
struct Family {
    first: u8,
    axes: u8,
    widest: u8,
}

impl Family {
    fn extend(self, dir: u8, gap: i32) -> Self {
        Self {
            first: if self.axes == 0 { dir } else { self.first },
            axes: self.axes | 1 << (dir % 2),
            widest: self.widest.max(gap as u8),
        }
    }

    fn index(self) -> usize {
        usize::from(self.first + 4 * self.axes + 16 * self.widest)
    }
}

struct Layout {
    boxes: Vec<Body>,
    hull: Body,
    family: Family,
    contact_cost: i32,
}

struct Move {
    parent: usize,
    tile: Body,
    hull: Body,
    contact_cost: i32,
}

struct Ranked<T> {
    score: i32,
    family: Family,
    item: T,
}

// Preserve different orientations, bends and corridor widths before filling
// the remaining places by score. Stable ties depend only on the trial variant.
fn retain<T>(mut list: Vec<Ranked<T>>, count: usize, variant: usize) -> Vec<Ranked<T>> {
    let mut seen = [false; 64];
    let mut faces = [false; 4];
    list.sort_by_key(|r| (r.score, (usize::from(r.family.first) + variant % 4) % 4));
    let mut keep = Vec::new();
    let mut extra = Vec::new();
    let mut rest = Vec::new();
    for r in list {
        let new_family = !std::mem::replace(&mut seen[r.family.index()], true);
        if !std::mem::replace(&mut faces[r.family.first as usize], true) {
            keep.push(r);
            if keep.len() == count {
                return keep;
            }
        } else if new_family {
            extra.push(r);
        } else {
            rest.push(r);
        }
    }
    let free = count - keep.len();
    keep.extend(extra.into_iter().chain(rest).take(free));
    keep
}

impl Link {
    fn other(self, i: usize) -> usize {
        if self.src == i {
            self.dst
        } else {
            self.src
        }
    }

    fn overlap(self, gap: i32) -> Option<i32> {
        match gap {
            1 => self.short.or(self.long).map(|n| n as i32),
            2 => self.long.map(|n| n.div_ceil(2) as i32),
            _ => self.long.map(|n| n as i32),
        }
    }
}

impl Graph {
    fn order(&self) -> Vec<usize> {
        let n = self.machines.len();
        let mut order = vec![0];
        let mut contacts = vec![0; n];
        let mut placed = vec![false; n];
        while order.len() < n {
            let i = *order.last().unwrap();
            placed[i] = true;
            for &id in &self.adjacent[i] {
                contacts[self.links[id].other(i)] += 1;
            }
            let next = (0..n)
                .filter(|&j| !placed[j])
                .max_by_key(|&j| {
                    (
                        contacts[j],
                        contacts[j] == 0 && j < self.outputs,
                        self.adjacent[j].len(),
                        Reverse(j),
                    )
                })
                .unwrap();
            order.push(next);
        }
        order
    }

    fn moves(&self, placed: &[usize], i: usize, beam: &[Layout]) -> Vec<Ranked<Move>> {
        let mut contacts = self.adjacent[i]
            .iter()
            .map(|&j| self.links[j])
            .filter(|e| placed.contains(&e.other(i)))
            .collect::<Vec<_>>();
        contacts.sort_by_key(|e| (e.long.is_some(), Reverse(e.short)));
        let side = self.machines[i].side;
        let mut moves = Vec::new();
        for (parent, state) in beam.iter().enumerate() {
            let edge = contacts.first();
            let anchor = edge.map_or(state.hull, |e| state.boxes[e.other(i)]);
            for dir in 0..4 {
                let low = -anchor.face(dir + 3);
                let high = anchor.face(dir + 1);
                for gap in 0..=3 {
                    let mut try_body = |start: i32| {
                        let tile = anchor.beside(dir, gap, start, side);
                        if placed.iter().any(|&id| state.boxes[id].overlaps(tile)) {
                            return;
                        }
                        let mut cost = state.contact_cost;
                        let mut family = state.family;
                        for &e in &contacts {
                            let peer = state.boxes[e.other(i)];
                            let (a, b) = if e.src == i {
                                (tile, peer)
                            } else {
                                (peer, tile)
                            };
                            let Some(band) = e.contact(a, b) else {
                                return;
                            };
                            let span = -b.face(band.dir + 2) - a.face(band.dir) - 1;
                            family = family.extend(band.dir, span);
                            let P(dx, dy) = a.center() - b.center();
                            let offset = if band.dir % 2 == 0 {
                                dx.abs()
                            } else {
                                dy.abs()
                            };
                            cost += offset + 2 * band.count as i32 + 3 * i32::from(band.long);
                        }
                        if contacts.is_empty() {
                            family = family.extend(dir, gap);
                        }
                        let hull = state.hull.merge(tile);
                        let dims = hull.hi - hull.lo + P(1, 1);
                        let score = 3 * dims.area() + 2 * (dims.0 + dims.1) + cost;
                        moves.push(Ranked {
                            score,
                            family,
                            item: Move {
                                parent,
                                tile,
                                hull,
                                contact_cost: cost,
                            },
                        });
                    };
                    if let Some(e) = edge {
                        if gap == 0 {
                            continue;
                        }
                        let Some(min) = e.overlap(gap) else {
                            continue;
                        };
                        if min > side.min(high - low + 1) {
                            continue;
                        }
                        for start in low + min - side..=high + 1 - min {
                            try_body(start);
                        }
                    } else {
                        let last = high + 1 - side;
                        let mid = (low + last).div_euclid(2);
                        try_body(low);
                        if last != low {
                            try_body(last);
                        }
                        if mid != low && mid != last {
                            try_body(mid);
                        }
                    }
                }
            }
        }
        moves
    }

    pub(super) fn search(&self, limit: usize, variant: usize) -> Vec<Pose> {
        let order = self.order();
        let side = self.machines[0].side;
        let first = Body::new(P(-side / 2, -side / 2), side);
        let mut beam = vec![Layout {
            boxes: vec![first; order.len()],
            hull: first,
            family: Family::default(),
            contact_cost: 0,
        }];
        let width = (limit.clamp(4, 20) + 4).min((144 / order.len()).clamp(6, 24));
        for k in 1..order.len() {
            let i = order[k];
            let moves = self.moves(&order[..k], i, &beam);
            if moves.is_empty() {
                return vec![];
            }
            let slots = if k + 1 == order.len() {
                2 * width
            } else {
                width
            };
            beam = retain(moves, slots, variant)
                .into_iter()
                .map(|r| {
                    let m = r.item;
                    let mut boxes = beam[m.parent].boxes.clone();
                    boxes[i] = m.tile;
                    Layout {
                        boxes,
                        hull: m.hull,
                        family: r.family,
                        contact_cost: m.contact_cost,
                    }
                })
                .collect();
        }
        let mut poses = Vec::new();
        for state in beam {
            let Some((pose, active)) = self.assign(&state.boxes) else {
                continue;
            };
            let Some(service) = self.service_cost(&state.boxes, &active) else {
                continue;
            };
            let dims = state.hull.hi - state.hull.lo + P(1, 1);
            let score = 3 * dims.area() + 2 * (dims.0 + dims.1) + state.contact_cost + service;
            poses.push(Ranked {
                score,
                family: state.family,
                item: pose,
            });
        }
        retain(poses, limit, variant)
            .into_iter()
            .map(|r| r.item)
            .collect()
    }
}
