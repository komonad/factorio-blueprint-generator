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
    band: Option<(i32, i32)>,
}

impl Front {
    fn local(&self, p: P) -> bool {
        self.band
            .is_none_or(|(first, end)| p.1 >= first && p.1 < end)
    }

    fn flood(&mut self, b: &Board, seeds: impl IntoIterator<Item = P>) {
        let mut queue = VecDeque::from_iter(seeds);
        while let Some(p) = queue.pop_front() {
            if self.local(p) && b.get(p).is_some_and(|e| e.name == HEAT) && self.hot.insert(p) {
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
                || !self.local(q)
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
    let mut gates = ignition::export_gates(b);
    gates.sort_unstable_by_key(|pin| pin.p.1);
    for (i, gate) in gates.iter().enumerate() {
        // Neighboring rows may exchange heat after startup. Each feeder
        // still needs to thaw its pickups without heat from another row.
        let middle = |other: &Pin| (gate.p.1 + other.p.1 + 1).div_euclid(2);
        let lo = if i == 0 {
            i32::MIN
        } else {
            middle(&gates[i - 1])
        };
        let hi = gates.get(i + 1).map_or(i32::MAX, middle);
        let mut start = Front {
            band: Some((lo, hi)),
            ..Front::default()
        };
        for e in &b.entities {
            if start.local(e.pos) && e.name == TOWER && e.attrs["items"].is_array() {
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
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{E, S};
    #[test]
    fn a_long_cross_panel_detour_does_not_verify_a_local_pickup() -> Answer<()> {
        let mut b = Board::default();
        b.add(TOWER, P(5, 3), N, json!({}))?;
        for p in [P(5, 5), P(5, 6), P(6, 6), P(7, 6), P(7, 5)] {
            b.add(HEAT, p, N, json!({}))?;
        }
        let mut start = Front {
            band: Some((0, 6)),
            ..Front::default()
        };
        start.ignite(&b, P(5, 3));
        assert!(start.hot.contains(&P(5, 5)));
        assert!(!start.hot.contains(&P(7, 5)));
        Ok(())
    }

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
