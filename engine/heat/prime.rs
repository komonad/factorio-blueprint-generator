//! The tile where a burner picks up its first item must already be warm.
//! A contact supplied only by that same burner cannot start a cold belt.
use super::ignition;
use crate::{board::*, geometry::heating_sockets, plan::Answer};
use serde_json::json;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, BinaryHeap, VecDeque},
};

#[derive(Default)]
struct Front {
    hot: BTreeSet<P>,
    sockets: BTreeSet<P>,
}

impl Front {
    fn flood(&mut self, b: &Board, seeds: impl IntoIterator<Item = P>) {
        let mut queue = VecDeque::from_iter(seeds);
        while let Some(p) = queue.pop_front() {
            if b.get(p).is_some_and(|e| e.name == HEAT) && self.hot.insert(p) {
                queue.extend(p.neighbors());
            }
        }
    }

    fn ignite(&mut self, b: &Board, center: P) {
        self.hot.extend(square(center, 3));
        let mouths = heating_sockets()
            .map(|(x, y, _)| center + P(x, y))
            .collect::<Vec<_>>();
        self.sockets.extend(&mouths);
        self.flood(b, mouths);
    }

    fn supply(&mut self, b: &mut Board, p: P) -> Answer<()> {
        if square(p, 3).any(|q| self.hot.contains(&q)) {
            return Ok(());
        }
        let (lo, hi) = b.bounds();
        let mut seen = BTreeMap::new();
        let mut heap = BinaryHeap::new();
        let mut visit = |q: P, prev: P, cost: usize, depth: usize, heap: &mut BinaryHeap<_>| {
            if q.0 <= lo.0
                || q.0 >= hi.0 - 1
                || !(q - lo).inside(hi - lo)
                || b.get(q).is_some_and(|e| e.name != HEAT)
                || b.heat_clearance.contains(&q)
                || seen.contains_key(&q)
            {
                return;
            }
            seen.insert(q, prev);
            heap.push(Reverse((
                cost + usize::from(b.get(q).is_none()),
                depth + 1,
                q,
            )));
        };
        for q in square(p, 3) {
            visit(q, q, 0, 0, &mut heap);
        }
        let mut end = loop {
            let Some(Reverse((cost, depth, q))) = heap.pop() else {
                return Err(format!("燃料带缺少上游热源 {p:?}"));
            };
            if self.hot.contains(&q) || self.sockets.contains(&q) {
                break q;
            }
            for r in q.neighbors() {
                visit(r, q, cost, depth, &mut heap);
            }
        };
        let mut path = Vec::new();
        loop {
            if b.get(end).is_none() {
                b.add(HEAT, end, N, json!({}))?;
            }
            path.push(end);
            if end == seen[&end] {
                break;
            }
            end = seen[&end];
        }
        self.flood(b, path);
        Ok(())
    }
}

pub(super) fn connect(b: &mut Board) -> Answer<()> {
    let Some(gate) = ignition::export_gate(b) else {
        return Ok(());
    };
    let mut start = Front::default();
    for e in &b.entities {
        if e.name == TOWER && e.attrs["items"].is_array() {
            start.ignite(b, e.pos);
        }
    }
    let mut taps = BTreeMap::<P, Vec<P>>::new();
    for e in b.entities.iter().filter(|e| e.name == "burner-inserter") {
        let pickup = e.pos.step(e.d, 1);
        if pickup.1 != gate.p.1 {
            continue;
        }
        if let Some(tower) = b.get(e.pos.step(e.d, -1)).filter(|v| v.name == TOWER) {
            taps.entry(pickup).or_default().push(tower.pos);
        }
    }
    let Some((first, _)) = taps.first_key_value() else {
        return Err("自供料带缺少接力塔".into());
    };
    let last = taps.last_key_value().unwrap().0;
    for x in first.0..=last.0 {
        let p = P(x, gate.p.1);
        if b.get(p)
            .is_some_and(|e| e.name.ends_with("belt") && e.d == gate.d)
        {
            start.supply(b, p)?;
        }
        for &center in taps.get(&p).into_iter().flatten() {
            start.ignite(b, center);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{E, S};
    #[test]
    fn an_unlit_tower_cannot_thaw_its_own_pickup() -> Answer<()> {
        let mut b = Board::default();
        b.add(TOWER, P(7, 7), N, json!({}))?;
        b.add(TOWER, P(8, 1), N, json!({}))?;
        b.add("burner-inserter", P(7, 5), N, json!({}))?;
        b.add("burner-inserter", P(8, 3), S, json!({}))?;
        for x in 4..=12 {
            b.belt(P(x, 4), E)?;
        }
        for p in [
            P(5, 7),
            P(5, 6),
            P(5, 5),
            P(6, 5),
            P(10, 1),
            P(10, 2),
            P(10, 3),
            P(9, 3),
        ] {
            b.add(HEAT, p, N, json!({}))?;
        }
        let mut front = Front::default();
        front.ignite(&b, P(7, 7));
        let tap = P(8, 4);
        assert!(!square(tap, 3).any(|p| front.hot.contains(&p)));
        let n = b.entities.len();
        front.supply(&mut b, tap)?;
        assert!(square(tap, 3).any(|p| front.hot.contains(&p)));
        assert_eq!(b.entities.len(), n + 3);
        front.supply(&mut b, tap)?;
        assert_eq!(b.entities.len(), n + 3);
        Ok(())
    }
}
