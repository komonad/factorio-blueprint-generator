//! Exhaustive geometry for two recyclers facing a straight input belt.
//! Each ejection hits the next machine or a chest with one short inserter.

use super::{ejection, RECYCLER};
use crate::board::{dimensions, tiles, P};
use serde_json::{json, Value};
use std::{collections::BTreeSet, sync::OnceLock};

type Machine = (P, u8);
const LINKS: [Option<u8>; 5] = [None, Some(0), Some(1), Some(2), Some(3)];

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Pair {
    /// Width and occupied depth from the belt. Row zero is the belt itself.
    pub size: P,
    pub machines: [Machine; 2],
    /// Direction from each ejection chest to the receiving recycler.
    pub transfer: [Option<u8>; 2],
    pub left: i32,
    pub face: i32,
}

fn footprint((p, d): Machine) -> impl Iterator<Item = P> {
    tiles(p, dimensions(RECYCLER, d))
}

fn target((p, d): Machine, link: Option<u8>) -> P {
    let drop = ejection(p, d);
    link.map_or(drop, |dir| drop.step(dir, 2))
}

impl Pair {
    fn fit(machines: [Machine; 2], transfer: [Option<u8>; 2]) -> Option<Self> {
        let mut occupied = BTreeSet::new();
        for (i, &(p, d)) in machines.iter().enumerate() {
            if !footprint(machines[1 - i]).any(|q| q == target((p, d), transfer[i]))
                || !footprint((p, d)).all(|q| occupied.insert(q))
            {
                return None;
            }
            if let Some(dir) = transfer[i] {
                let drop = ejection(p, d);
                if !occupied.insert(drop) || !occupied.insert(drop.step(dir, 1)) {
                    return None;
                }
            }
        }
        let lo = P(occupied.first()?.0, occupied.iter().map(|p| p.1).min()?);
        let hi = P(occupied.last()?.0, occupied.iter().map(|p| p.1).max()?);
        let P(face, h) = dimensions(RECYCLER, machines[0].1);
        if machines[0].0 .1 - h / 2 != lo.1 {
            return None;
        }
        let machines = machines.map(|(p, d)| (p - lo + P(0, 2), d));
        Some(Self {
            size: hi - lo + P(1, 2),
            left: machines[0].0 .0 - face / 2,
            machines,
            transfer,
            face,
        })
    }

    pub fn report(&self) -> Value {
        json!({"width":self.size.0,"depth_from_belt":self.size.1,
            "pickup_columns":(self.left..self.left+self.face).collect::<Vec<_>>(),
            "machines":self.machines.map(|(p,d)|{
                let P(x,y) = p;
                let P(a,b) = ejection(p,d);
                json!({"x":x,"y":y,"direction":d,"drop":[a,b]})
            }),
            "chest_transfer_directions":self.transfer})
    }
}

fn enumerate() -> Vec<Pair> {
    let mut result = BTreeSet::new();
    for da in 0..4 {
        let a = (P(0, 0), da);
        for ab in LINKS {
            for db in 0..4 {
                // A receiving tile pins the second center, so no bounding box
                // or maximum separation is needed to close the search.
                for offset in footprint((P(0, 0), db)) {
                    let b = (target(a, ab) - offset, db);
                    for ba in LINKS {
                        if let Some(pair) = Pair::fit([a, b], [ab, ba]) {
                            result.insert(pair);
                        }
                    }
                }
            }
        }
    }
    result.into_iter().collect()
}

pub(crate) fn catalog() -> &'static [Pair] {
    static ALL: OnceLock<Vec<Pair>> = OnceLock::new();
    ALL.get_or_init(enumerate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchored_search_covers_every_relative_translation() {
        // A drop is at most three tiles from A, the transfer spans two,
        // and any receiving tile is at most two from B along each axis.
        let mut brute = BTreeSet::new();
        for da in 0..4 {
            for db in 0..4 {
                for y in -7..=7 {
                    for x in -7..=7 {
                        for ab in LINKS {
                            for ba in LINKS {
                                if let Some(p) = Pair::fit([(P(0, 0), da), (P(x, y), db)], [ab, ba])
                                {
                                    brute.insert(p);
                                }
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(catalog(), brute.into_iter().collect::<Vec<_>>());
        for bins in 0..=2 {
            assert!(catalog()
                .iter()
                .any(|p| p.transfer.iter().flatten().count() == bins));
        }
    }

    #[test]
    fn every_declared_pickup_and_transfer_has_a_clear_path() {
        use crate::board::{Board, BULK, N};
        for pair in catalog() {
            let mut board = Board::default();
            for &(p, d) in &pair.machines {
                board.add(RECYCLER, p, d, json!({})).unwrap();
            }
            for (i, &(p, d)) in pair.machines.iter().enumerate() {
                let mut end = ejection(p, d);
                if let Some(dir) = pair.transfer[i] {
                    board.add("steel-chest", end, N, json!({})).unwrap();
                    board
                        .add(BULK, end.step(dir, 1), dir ^ 2, json!({}))
                        .unwrap();
                    end = end.step(dir, 2);
                }
                assert_eq!(board.get(end).unwrap().pos, pair.machines[1 - i].0);
            }
            for x in pair.left..pair.left + pair.face {
                board.add(BULK, P(x, 1), N, json!({})).unwrap();
                assert_eq!(board.get(P(x, 2)).unwrap().pos, pair.machines[0].0);
            }
            assert_eq!(board.bounds(), (P(0, 1), pair.size + P(0, 1)));
        }
    }
}
