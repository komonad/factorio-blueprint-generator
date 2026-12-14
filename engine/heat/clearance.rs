//! Keep an orthogonal path into each row while beacon placement can still change.
//! A tile buried between two belt lines can have local space and no connection.

use super::Crossings;
use crate::board::*;
use crate::catalog::data;
use std::collections::{BTreeMap, BTreeSet};

fn isolated(b: &Board, options: &Crossings) -> usize {
    let (lo, end) = b.bounds();
    let start = lo - P(1, 1);
    let size = end + P(1, 1) - start;
    let mut reached = vec![false; size.area() as usize];
    let mut queue = vec![start];
    reached[0] = true;
    while let Some(p) = queue.pop() {
        for q in p.neighbors() {
            let u = q - start;
            if !u.inside(size) {
                continue;
            }
            let slot = &mut reached[u.index(size.0)];
            if *slot || (b.occ.contains_key(&q) && !options.allows(q)) {
                continue;
            }
            *slot = true;
            queue.push(q);
        }
    }
    let rates = &data().heat_watts;
    b.entities
        .iter()
        .filter(|e| {
            rates.get(&e.name).is_some_and(|v| *v > 0.)
                && !e.contact().any(|p| reached[(p - start).index(size.0)])
        })
        .count()
}

fn enough(b: &Board, required: usize) -> bool {
    b.entities.iter().filter(|e| !e.recipe.is_empty()).all(|m| {
        let (x, y) = m.center();
        b.entities
            .iter()
            .filter(|e| e.name == BEACON)
            .filter(|t| {
                let (u, v) = t.center();
                (x - u).abs() <= m.size.0 as f64 / 2. + 4.
                    && (y - v).abs() <= m.size.1 as f64 / 2. + 4.
            })
            .take(required)
            .count()
            == required
    })
}

fn shifted(b: &Board, ids: &[usize], dx: i32, required: usize) -> Option<Board> {
    let mut next = b.clone();
    for &i in ids {
        for p in b.entities[i].tiles() {
            next.occ.remove(&p);
        }
    }
    for &i in ids {
        let t = &mut next.entities[i];
        t.pos.0 += dx;
        for p in t.tiles() {
            if next.reserved.contains(&p) || next.occ.insert(p, i).is_some() {
                return None;
            }
        }
    }
    enough(&next, required).then_some(next)
}

pub fn prepare(b: &mut Board, required: usize) -> bool {
    let options = Crossings::new(b, &BTreeSet::new());
    let mut missing = isolated(b, &options);
    if missing == 0 {
        return true;
    }
    if required == 0 {
        return false;
    }
    let mut rows = BTreeMap::<i32, Vec<usize>>::new();
    for (i, e) in b.entities.iter().enumerate() {
        if e.name == BEACON {
            rows.entry(e.pos.1).or_default().push(i);
        }
    }
    for ids in rows.values_mut() {
        ids.sort_by_key(|&i| b.entities[i].pos.0);
    }
    // Move a prefix or suffix as a unit to open a one-tile service corridor.
    // Relative ordering and the minimum beacon coverage are preserved.
    for _ in 0..4 {
        let mut best = None;
        let mut score = (missing, i32::MAX, usize::MAX);
        for n in 1..=2 {
            for row in rows.values() {
                for len in 1..=row.len() {
                    for (ids, dx) in [(&row[..len], -n), (&row[row.len() - len..], n)] {
                        let Some(next) = shifted(b, ids, dx, required) else {
                            continue;
                        };
                        let count = isolated(&next, &options);
                        if count >= missing {
                            continue;
                        }
                        let (lo, hi) = next.bounds();
                        let value = (count, (hi - lo).area(), len);
                        if value < score {
                            best = Some(next);
                            score = value;
                        }
                    }
                }
            }
            if score.0 == 0 {
                break;
            }
        }
        let Some(next) = best else {
            return false;
        };
        *b = next;
        missing = score.0;
        if missing == 0 {
            return true;
        }
    }
    false
}

/// Evaluate many prospective junctions on one fixed board. An 11 by 11 window
/// fits into a single integer, with one guard column on either edge.
#[derive(Default)]
pub struct Clearance {
    size: P,
    free: Vec<bool>,
    needs: Vec<bool>,
    hot: Vec<bool>,
    ports: Vec<bool>,
}

impl Clearance {
    pub fn new(b: &Board, size: P, guard: &BTreeSet<P>) -> Self {
        let (roots, hot) = super::sources(b);
        if roots.is_empty() {
            return Self::default();
        }
        let n = size.area() as usize;
        let mut result = Self {
            size,
            free: vec![false; n],
            needs: vec![false; n],
            hot: vec![false; n],
            ports: vec![false; n],
        };
        let options = Crossings::new(b, &BTreeSet::new());
        let width = size.0;
        let mut pending = Vec::new();
        for p in hot {
            if p.inside(size) {
                result.hot[p.index(width)] = true;
            }
        }
        for p in roots {
            if p.inside(size) {
                result.ports[p.index(width)] = true;
                pending.push(p);
            }
        }
        while let Some(p) = pending.pop() {
            if !p.inside(size) || p.0 == 0 || p.0 == width - 1 || result.free[p.index(width)] {
                continue;
            }
            if guard.contains(&p) || (b.occ.contains_key(&p) && !options.allows(p)) {
                continue;
            }
            result.free[p.index(width)] = true;
            pending.extend(p.neighbors());
        }
        for &p in guard {
            if p.inside(size) {
                result.needs[p.index(width)] = true;
            }
        }
        for e in &b.entities {
            if e.size == P(1, 1) && data().heat_watts.get(&e.name).is_some_and(|v| *v > 0.) {
                result.needs[e.pos.index(width)] = true;
            }
        }
        result
    }

    pub fn score(&self, body: &[P], approaches: &[P]) -> i32 {
        if self.free.is_empty() {
            return 0;
        }
        let w = self.size.0;
        let origin = body[0] - P(5, 5);
        let mut available = 0u128;
        let mut start = 0u128;
        let mut hot = 0u128;
        let mut required = 0u128;
        for p in rect(P(1, 0), P(10, 11)) {
            let q = origin + p;
            if !q.inside(self.size) {
                continue;
            }
            let i = q.index(w);
            let bit = 1u128 << p.index(11);
            if self.free[i] {
                available |= bit;
            }
            if matches!(p.0, 1 | 9) || matches!(p.1, 0 | 10) || self.ports[i] {
                start |= bit;
            }
            if self.hot[i] {
                hot |= bit;
            }
            if self.needs[i] && (2..9).contains(&p.0) && (1..10).contains(&p.1) {
                required |= bit;
            }
        }
        let mask = |points: &[P]| {
            points
                .iter()
                .map(|&q| q - origin)
                .filter(|p| p.inside(P(11, 11)))
                .fold(0u128, |v, p| v | (1u128 << p.index(11)))
        };
        let junction = mask(body);
        let approach = mask(approaches);
        required |= approach;
        if body.len() == 1 {
            required |= junction;
        }
        available &= !(junction | approach);
        let horizontal = |v: u128| v | v << 1 | v >> 1;
        let vertical = |v: u128| v | v << 11 | v >> 11;
        let mut reached = start & available;
        loop {
            let new = (horizontal(reached) | vertical(reached)) & available;
            if new == reached {
                break;
            }
            reached = new;
        }
        let covered = horizontal(vertical(reached | hot));
        let lost = (required & !covered).count_ones() + u32::from(junction & covered == 0);
        100 * lost as i32
    }
}
