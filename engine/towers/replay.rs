//! Rip up just the routes intersecting a replacement set of beacon pads.
//! Local cell entities are a stable prefix of every negotiated solution.
//! Unselected tunnel pairs remain occupied on both their surface and layer.

use super::{Board, Link, P};
use crate::board::square;
use crate::fabric;
use crate::plan::Job;
use std::collections::{BTreeMap, BTreeSet};

struct Paths {
    links: Vec<Vec<P>>,
    owners: BTreeMap<P, usize>,
}

impl Paths {
    fn index(base: &Board, b: &Board, links: &[Link]) -> Self {
        let tunnels = b
            .tunnels
            .iter()
            .skip(base.tunnels.len())
            .filter(|u| u.layer != 3)
            .map(|u| (u.a, u.b))
            .collect::<BTreeMap<_, _>>();
        let mut owners = BTreeMap::new();
        let mut lines = Vec::new();
        for (id, link) in links.iter().enumerate() {
            let mut p = link.from.next();
            let mut path = Vec::new();
            while p != link.to.p && path.len() < b.entities.len() {
                let Some(&i) = b.occ.get(&p) else { break };
                let e = &b.entities[i];
                if i < base.entities.len()
                    || !e.name.ends_with("belt")
                    || !e.cargo.contains(&link.item)
                    || owners.contains_key(&p)
                {
                    break;
                }
                path.push(p);
                if let Some(&q) = tunnels.get(&p) {
                    p = q;
                } else {
                    p = p.step(e.d, 1);
                }
            }
            if p == link.to.p {
                owners.extend(path.iter().map(|&p| (p, id)));
            }
            lines.push(path);
        }
        Self {
            links: lines,
            owners,
        }
    }
}

/// A routed tunnel can reuse a machine's surface pipe as its first mouth.
/// Restore that terminal when the far mouth is removed with its network.
fn retract(base: &Board, original: &Board, remove: &BTreeSet<P>) -> Option<Board> {
    let mut draft = original.clone();
    for t in &original.tunnels {
        let (a, z) = (remove.contains(&t.a), remove.contains(&t.b));
        if a == z {
            continue;
        }
        let p = if a { t.b } else { t.a };
        let pin = base.get(p).filter(|e| t.layer == 3 && e.name == "pipe")?;
        draft.entities[draft.occ[&p]] = pin.clone();
    }
    draft
        .tunnels
        .retain(|t| !remove.contains(&t.a) && !remove.contains(&t.b));
    draft.entities.retain(|e| !remove.contains(&e.pos));
    draft.occ.clear();
    for (i, e) in draft.entities.iter().enumerate() {
        draft.occ.extend(e.tiles().map(|p| (p, i)));
    }
    Some(draft)
}

pub(super) struct Replay<'a> {
    pub base: &'a Board,
    pub b: &'a Board,
    pub links: &'a [Link],
    pub job: &'a Job,
    pub size: P,
    paths: Paths,
}

impl<'a> Replay<'a> {
    pub fn new(base: &'a Board, b: &'a Board, links: &'a [Link], job: &'a Job, size: P) -> Self {
        Self {
            base,
            b,
            links,
            job,
            size,
            paths: Paths::index(base, b, links),
        }
    }

    pub fn price(&self, p: P) -> Option<f64> {
        let mut value = 0.;
        let mut cuts = BTreeSet::new();
        let mut wet = BTreeSet::new();
        for t in square(p, 3) {
            if let Some(&i) = self.b.occ.get(&t) {
                if i < self.base.entities.len() {
                    return None;
                }
                let e = &self.b.entities[i];
                if let Some(&id) = self.paths.owners.get(&t) {
                    if cuts.insert(id) {
                        value += 5.;
                    }
                } else if matches!(e.name.as_str(), "pipe" | "pipe-to-ground") {
                    if wet.insert(e.cargo.first()?) {
                        value += 12.;
                    }
                } else {
                    return None;
                }
                value += 1.;
            }
        }
        Some(value)
    }

    /// Use a private board for each edit. Inactive fluids retain their pipes
    /// and forbid new contacts but have no routable terminals in this solve.
    pub fn run(
        &self,
        cuts: &BTreeSet<P>,
        prices: &BTreeMap<P, i32>,
        seed: u32,
    ) -> Option<(Board, usize)> {
        let base = self.base;
        let original = self.b;
        let mut active = BTreeSet::new();
        let mut fluids = BTreeSet::new();
        for &p in cuts {
            if let Some(&i) = original.occ.get(&p) {
                if i < base.entities.len() {
                    return None;
                }
                let e = &original.entities[i];
                if let Some(&id) = self.paths.owners.get(&p) {
                    active.insert(id);
                } else if matches!(e.name.as_str(), "pipe" | "pipe-to-ground") {
                    fluids.insert(e.cargo.first()?.clone());
                } else {
                    return None;
                }
            }
        }
        if active.is_empty() && fluids.is_empty() {
            return None;
        }
        let mut remove = active
            .iter()
            .flat_map(|&i| self.paths.links[i].iter().copied())
            .collect::<BTreeSet<_>>();
        for e in original.entities.iter().skip(base.entities.len()) {
            if matches!(e.name.as_str(), "pipe" | "pipe-to-ground")
                && e.cargo.first().is_some_and(|k| fluids.contains(k))
            {
                remove.insert(e.pos);
            }
        }
        let mut draft = retract(base, original, &remove)?;
        draft.reserved.extend(cuts);
        draft.pipes = base
            .pipes
            .iter()
            .filter(|(k, _)| fluids.contains(*k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        draft.terminals = base
            .terminals
            .iter()
            .filter(|(k, _)| fluids.contains(*k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if !fluids.is_empty() {
            for (k, points) in &original.pipes {
                if !fluids.contains(k) {
                    for &p in points {
                        for q in p.neighbors() {
                            draft.openings.insert(q, k.clone());
                        }
                    }
                }
            }
        }
        let links = active
            .into_iter()
            .map(|i| self.links[i].clone())
            .collect::<Vec<_>>();
        let rounds =
            fabric::negotiated(&mut draft, self.size, &links, seed, prices, self.job).ok()?;
        if cuts.iter().any(|p| draft.occ.contains_key(p)) {
            return None;
        }
        for (k, v) in &original.pipes {
            if !fluids.contains(k) {
                draft.pipes.insert(k.clone(), v.clone());
            }
        }
        for (k, v) in &original.terminals {
            if !fluids.contains(k) {
                draft.terminals.insert(k.clone(), v.clone());
            }
        }
        draft.openings = original.openings.clone();
        draft.reserved = original.reserved.clone();
        Some((draft, rounds))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{Pin, E, TURBO};

    #[test]
    fn rerouting_a_fluid_restores_its_reused_socket() {
        let mut base = Board::default();
        let a = P(2, 8);
        let z = P(8, 8);
        base.pipe(a, "water").unwrap();
        base.underground(P(1, 3), P(7, 3), E, 3).unwrap();
        let mut routed = base.clone();
        routed.connect_socket(a, z, E).unwrap();
        let draft = retract(&base, &routed, &BTreeSet::from([z])).unwrap();
        assert_eq!(draft.get(a).unwrap().name, "pipe");
        assert!(draft.get(z).is_none());
        assert_eq!(draft.tunnels.len(), 1);
        assert_eq!(routed.get(a).unwrap().name, "pipe-to-ground");
        crate::pipeline::check(&draft, crate::pipeline::LIMIT).unwrap();
    }

    #[test]
    fn a_belt_cannot_lose_only_one_of_its_mouths() {
        let mut routed = Board::default();
        routed.underground(P(2, 3), P(7, 3), E, 1).unwrap();
        assert!(retract(&Board::default(), &routed, &BTreeSet::from([P(7, 3)])).is_none());
    }

    #[test]
    fn local_belt_replay_keeps_parallel_shipments_and_rejects_endpoint_edits() {
        let mut base = Board::default();
        let mut links = Vec::new();
        for y in [3, 8] {
            let a = P(1, y);
            let z = P(15, y);
            base.belt(a, E).unwrap();
            base.belt(z, E).unwrap();
            links.push(Link {
                from: Pin::new(a, E),
                to: Pin::new(z, E),
                item: "iron-plate".into(),
                rate: 160.,
            });
        }
        let mut b = base.clone();
        for y in [3, 8] {
            for x in 2..15 {
                let p = P(x, y);
                b.belt(p, E).unwrap();
                b.tag(p, "iron-plate");
            }
        }
        let job = Job::default();
        let edit = Replay::new(&base, &b, &links, &job, P(17, 12));
        let prices = BTreeMap::new();
        assert!(edit.run(&BTreeSet::from([P(1, 3)]), &prices, 42).is_none());
        let cuts = square(P(8, 3), 3).collect::<BTreeSet<_>>();
        let (mut draft, _) = edit.run(&cuts, &prices, 42).unwrap();
        draft.beacon(P(8, 3)).unwrap();
        draft.open_spans().unwrap();
        assert!(draft.reserved.is_empty());
        assert!((2..15).all(|x| draft.get(P(x, 8)).unwrap().name == TURBO));
        assert_eq!(b.get(P(8, 3)).unwrap().name, TURBO);
    }
    #[test]
    fn local_pipe_replay_does_not_replace_an_adjacent_fluid() {
        let mut base = Board::default();
        let fluids = [(3, "water"), (8, "crude-oil")];
        for (y, k) in fluids {
            for x in [1, 15] {
                base.pipe(P(x, y), k).unwrap();
            }
        }
        let mut b = base.clone();
        for (y, k) in fluids {
            for x in 2..15 {
                b.pipe(P(x, y), k).unwrap();
            }
        }
        let job = Job::default();
        let edit = Replay::new(&base, &b, &[], &job, P(17, 12));
        let cuts = square(P(8, 3), 3).collect::<BTreeSet<_>>();
        let (draft, _) = edit.run(&cuts, &BTreeMap::new(), 2).unwrap();
        assert_eq!(draft.pipes["crude-oil"], b.pipes["crude-oil"]);
        assert_eq!(draft.terminals["crude-oil"], b.terminals["crude-oil"]);
        assert!((1..=15).all(|x| draft.get(P(x, 8)).unwrap().cargo == ["crude-oil"]));
        assert!(cuts.iter().all(|&p| draft.get(p).is_none()));
        assert!(draft.pipes["water"].iter().all(|&p| draft.get(p).is_some()));
    }
}
