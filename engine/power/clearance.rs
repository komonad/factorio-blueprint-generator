//! Shared pad clearance for routed belts and interchangeable inserter contacts.
//! A set of pads is committed together because one cut can invalidate another.

use crate::board::*;
use crate::fabric;
use crate::heat::Crossings;
use crate::plan::Answer;
use std::collections::{BTreeMap, BTreeSet};

type Pool = (Vec<P>, Vec<P>);

pub(crate) struct Clearance {
    belts: Crossings,
    pools: Vec<Pool>,
    arms: BTreeSet<P>,
}

impl Clearance {
    pub fn new(b: &Board) -> Self {
        Self::with_pins(b, BTreeSet::new(), true)
    }

    pub fn routing(b: &Board, links: &[fabric::Link]) -> Self {
        let pins = links.iter().flat_map(|l| [l.from.p, l.to.p]).collect();
        Self::with_pins(b, pins, false)
    }

    fn with_pins(b: &Board, mut pins: BTreeSet<P>, move_hands: bool) -> Self {
        let mut pools = Vec::new();
        let mut arms = BTreeSet::new();
        for t in &b.tails {
            pins.extend(t.channel());
            pins.extend((-2..=1).map(|k| t.drop.step(t.forward, k)));
        }
        for &[a, _, z, _] in &b.wires {
            pins.extend([b.entities[a - 1].pos, b.entities[z - 1].pos]);
        }
        if !move_hands {
            return Self {
                belts: Crossings::new(b, &pins),
                pools,
                arms,
            };
        }
        for (old, slots) in fabric::hand_pools(b) {
            if old.iter().any(|p| pins.contains(p)) {
                continue;
            }
            let e = b.get(old[0]).unwrap();
            let mut contacts = Vec::new();
            for &q in &slots {
                if !b.reserved.contains(&q) && !pins.contains(&q) {
                    contacts.push(q);
                }
            }
            if contacts.len() <= old.len() {
                continue;
            }
            // Alternative contacts must stay exposed even when the original
            // inserter moved before the tunnel mouths were selected.
            for &p in &contacts {
                for d in [1, -1] {
                    pins.insert(p.step(e.d, d));
                }
            }
            arms.extend(&old);
            pools.push((old, contacts));
        }
        Self {
            belts: Crossings::new(b, &pins),
            pools,
            arms,
        }
    }

    pub fn allows(&self, p: P) -> bool {
        self.belts.allows(p) || self.arms.contains(&p)
    }

    fn moves(&self, cuts: &BTreeSet<P>) -> Result<BTreeMap<P, P>, P> {
        let mut moves = BTreeMap::new();
        for (old, slots) in &self.pools {
            let mut free = slots
                .iter()
                .filter(|p| !cuts.contains(p) && !old.contains(p));
            for &p in old.iter().filter(|p| cuts.contains(p)) {
                moves.insert(p, *free.next().ok_or(p)?);
            }
        }
        Ok(moves)
    }

    pub fn conflict(&self, cuts: &BTreeSet<P>) -> Option<P> {
        self.moves(cuts)
            .err()
            .or_else(|| self.belts.conflicts(cuts).into_iter().next())
    }

    pub fn apply(&self, b: &mut Board, cuts: &BTreeSet<P>) -> Answer<()> {
        let moves = self
            .moves(cuts)
            .map_err(|p| format!("机械臂接触点不足 {p:?}"))?;
        self.belts.apply(b, cuts)?;
        for (&p, &q) in &moves {
            if let Some(e) = b.get(q) {
                return Err(format!("机械臂移位冲突 {:?} {}", q, e.name));
            }
            let id = b.occ.remove(&p).ok_or("机械臂接触点丢失")?;
            b.entities[id].pos = q;
            b.occ.insert(q, id);
        }
        if !moves.is_empty() {
            for (old, _) in &mut b.hands {
                for p in old {
                    if let Some(&q) = moves.get(p) {
                        *p = q;
                    }
                }
            }
        }
        Ok(())
    }
}
