//! Ordered assignment of inserters to an exposed belt. The state records
//! whether the preceding hand is still available to form a disjoint pair.
use super::LONG;
use crate::board::{rect, Board, Entity, P};
use crate::catalog::data;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug)]
struct Pad {
    at: P,
    cut: Option<(P, u8, i32)>,
}

impl Pad {
    fn stay(at: P) -> Self {
        Self { at, cut: None }
    }
    fn saving(&self) -> i32 {
        self.cut.map_or(0, |c| c.2)
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Score {
    saved: i32,
    pairs: usize,
    balance: i64,
    movement: Reverse<i32>,
}

struct Step {
    score: Score,
    predecessor: usize,
    free: bool,
    pad: Pad,
}

fn assign(row: &[(usize, Vec<Pad>)]) -> Vec<Pad> {
    let center = row.first().unwrap().1[0].at + row.last().unwrap().1[0].at;
    let mut history = Vec::<Vec<Step>>::with_capacity(row.len());
    for (_, options) in row {
        let mut next = Vec::new();
        for &pad in options {
            let base = Score {
                saved: pad.saving(),
                pairs: 0,
                balance: 0,
                movement: Reverse(pad.at.distance(options[0].at)),
            };
            let Some(prev) = history.last() else {
                next.push(Step {
                    score: base,
                    predecessor: 0,
                    free: true,
                    pad,
                });
                continue;
            };
            let mut best: [Option<Step>; 2] = [None, None];
            for (index, step) in prev.iter().enumerate() {
                if step.pad.at >= pad.at {
                    continue;
                }
                let pair = step.free && step.pad.at.distance(pad.at) == 1;
                let score = Score {
                    saved: step.score.saved + base.saved,
                    pairs: step.score.pairs + usize::from(pair),
                    balance: step.score.balance
                        + if pair {
                            i64::from((pad.at + step.pad.at).distance(center))
                        } else {
                            0
                        },
                    movement: Reverse(step.score.movement.0 + base.movement.0),
                };
                let slot = &mut best[usize::from(pair)];
                if slot.as_ref().is_none_or(|s| s.score < score) {
                    *slot = Some(Step {
                        score,
                        predecessor: index,
                        free: !pair,
                        pad,
                    });
                }
            }
            next.extend(best.into_iter().flatten());
        }
        history.push(next);
    }
    let mut index = history
        .last()
        .unwrap()
        .iter()
        .enumerate()
        .max_by_key(|(_, s)| s.score)
        .unwrap()
        .0;
    let mut result = Vec::new();
    for layer in history.iter().rev() {
        let step = &layer[index];
        index = step.predecessor;
        result.push(step.pad);
    }
    result.reverse();
    result
}

fn reach(e: &Entity) -> i32 {
    if e.name == LONG {
        2
    } else {
        1
    }
}

struct Limits {
    protected: BTreeSet<P>,
    contacts: BTreeMap<P, usize>,
    power: BTreeSet<P>,
    platform: bool,
    observed: BTreeSet<String>,
}

impl Limits {
    fn new(b: &Board, platform: bool) -> Self {
        let mut protected = BTreeSet::new();
        let mut contacts = BTreeMap::new();
        let mut power = BTreeSet::new();
        let mut observed = BTreeSet::new();
        for &[a, _, z, _] in &b.wires {
            for id in [a, z] {
                let e = &b.entities[id - 1];
                protected.extend(e.tiles());
                if e.name.ends_with("belt") {
                    observed.extend(e.cargo.iter().cloned());
                }
            }
        }
        for t in &b.tails {
            protected.extend(t.channel());
            protected.extend((-2..=0).map(|i| t.drop.step(t.forward, i)));
        }
        for t in &b.tunnels {
            if t.layer != 3 {
                protected.extend(t.inside());
            }
        }
        for e in &b.entities {
            if e.name.ends_with("inserter") {
                for n in [-reach(e), reach(e)] {
                    *contacts.entry(e.pos.step(e.d, n)).or_default() += 1;
                }
            }
            let grade = e.attrs["quality"].as_str().unwrap_or("normal");
            if let Some(r) = crate::power::supply_radius(&e.name, grade) {
                let lo = r as i32;
                let hi = (2. * r) as i32 - lo;
                power.extend(rect(e.pos - P(lo, lo), e.pos + P(hi, hi)));
            }
        }
        Self {
            protected,
            contacts,
            power,
            platform,
            observed,
        }
    }
}

fn incoming(b: &Board, p: P, d: u8) -> bool {
    b.get(p.step(d, -1)).is_some_and(|e| {
        e.d == d
            && e.attrs["type"] != "input"
            && (e.name.ends_with("belt")
                || e.name.ends_with("splitter")
                || e.name.ends_with("loader"))
    })
}

fn ends_at(b: &Board, p: P, d: u8, pickup: bool) -> bool {
    if pickup {
        b.get(p.step(d, 1)).is_none_or(|e| {
            !e.name.ends_with("belt")
                && !e.name.ends_with("splitter")
                && !e.name.ends_with("loader")
        })
    } else {
        !incoming(b, p, d)
    }
}

fn options(b: &Board, limits: &Limits, arm: &Entity) -> Vec<Pad> {
    let p = arm.pos;
    let mut choices = vec![Pad::stay(p)];
    if limits.protected.contains(&p) || arm.attrs.get("control_behavior").is_some() {
        return choices;
    }
    let r = reach(arm);
    let pickup = b
        .get(p.step(arm.d, -r))
        .is_some_and(|e| !e.recipe.is_empty());
    let toward = if pickup { -r } else { r };
    let Some(machine) = b.get(p.step(arm.d, toward)) else {
        return choices;
    };
    let start = p.step(arm.d, -toward);
    let Some(belt) = b.get(start) else {
        return choices;
    };
    let d = belt.d;
    if machine.recipe.is_empty()
        || machine.attrs.get("control_behavior").is_some()
        || !belt.name.ends_with("transport-belt")
        || d % 2 == arm.d % 2
        || belt.cargo.is_empty()
        || belt
            .cargo
            .iter()
            .any(|k| limits.observed.contains(k) || data().spoil_ticks.contains_key(k))
        || limits.contacts.get(&start) != Some(&1)
    {
        return choices;
    }

    let plain = |q| {
        !limits.protected.contains(&q)
            && b.get(q).is_some_and(|e| {
                e.name == belt.name
                    && e.d == d
                    && e.cargo == belt.cargo
                    && e.attrs.get("control_behavior").is_none()
            })
            && !incoming(b, q, (d + 1) % 4)
            && !incoming(b, q, (d + 3) % 4)
    };
    if !plain(start) {
        return choices;
    }
    let end = ends_at(b, start, d, pickup);
    for sign in [-1, 1] {
        for n in 1.. {
            let at = p.step(d, sign * n);
            if b.get(at.step(arm.d, toward))
                .is_none_or(|e| e.pos != machine.pos)
            {
                break;
            }
            let q = at.step(arm.d, -toward);
            if !plain(q) || limits.contacts.contains_key(&q) {
                break;
            }
            if b.occ.contains_key(&at)
                || b.reserved.contains(&at)
                || limits.contacts.contains_key(&at)
                || (!limits.platform && !limits.power.contains(&at))
            {
                continue;
            }
            let cut =
                (end && (sign < 0) == pickup).then_some((start, if pickup { d ^ 2 } else { d }, n));
            choices.push(Pad { at, cut });
        }
    }
    choices
}

/// Keep reach, machine, belt tier, insertion side and contact order invariant.
/// A private belt endpoint can move with its only consumer or producer.
pub(crate) fn space(b: &mut Board, platform: bool) {
    let mut rows = BTreeMap::<(u8, i32), Vec<usize>>::new();
    for (id, e) in b.entities.iter().enumerate() {
        if e.name.ends_with("inserter") {
            let line = if e.d % 2 == 0 { e.pos.1 } else { e.pos.0 };
            rows.entry((e.d, line)).or_default().push(id);
        }
    }
    let mut limits = Limits::new(b, platform);
    let mut removed = BTreeSet::new();
    for ids in rows.values_mut() {
        ids.sort_by_key(|&id| b.entities[id].pos);
        let row = ids
            .iter()
            .map(|&id| (id, options(b, &limits, &b.entities[id])))
            .collect::<Vec<_>>();
        if row.iter().all(|(_, pads)| pads.len() == 1) {
            continue;
        }
        for (pad, (id, _)) in assign(&row).into_iter().zip(row) {
            let e = &mut b.entities[id];
            if e.pos == pad.at {
                continue;
            }
            b.occ.remove(&e.pos);
            e.pos = pad.at;
            b.occ.insert(e.pos, id);
            for n in [-reach(e), reach(e)] {
                *limits.contacts.entry(e.pos.step(e.d, n)).or_default() += 1;
            }
            if let Some((pos, d, n)) = pad.cut {
                for i in 0..n {
                    let tile = pos.step(d, i);
                    removed.insert(tile);
                    limits.protected.insert(tile);
                }
            }
        }
    }
    b.remove_unwired(&removed);
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{BULK, E, N, POLE, STACK};
    use serde_json::json;

    fn line() -> Board {
        let mut b = Board::default();
        for x in [0, 3] {
            let id = b
                .add("assembling-machine-3", P(x, 0), N, json!({}))
                .unwrap();
            b.entities[id].recipe = "iron-gear-wheel".into();
            for (y, kind, item) in [(-2, BULK, "iron-plate"), (2, STACK, "iron-gear-wheel")] {
                b.add(kind, P(x, y), N, json!({})).unwrap();
                b.tag(P(x, y), item);
            }
        }
        for (y, range, item) in [(-3, -3..=3, "iron-plate"), (3, 0..=7, "iron-gear-wheel")] {
            for x in range {
                b.belt(P(x, y), E).unwrap();
                b.tag(P(x, y), item);
            }
        }
        b.add(POLE, P(6, 0), N, json!({})).unwrap();
        b
    }

    #[test]
    fn platform_inserters_can_move_without_poles() {
        let mut b = line();
        b.remove_unwired(&BTreeSet::from([P(6, 0)]));
        let original = b.occ.clone();
        space(&mut b, false);
        assert_eq!(b.occ, original);
        space(&mut b, true);
        assert!(b.get(P(3, -3)).is_none() && b.get(P(0, 3)).is_none());
    }

    #[test]
    fn a_common_edge_pairs_both_faces_and_shortens_the_private_ends() {
        let mut b = line();
        let initial = b.entities.len();
        space(&mut b, false);
        assert_eq!(b.entities.len(), initial - 2);
        for y in [-2, 2] {
            for x in [1, 2] {
                let arm = b.get(P(x, y)).unwrap();
                assert!(arm.name.ends_with("inserter"));
                assert_eq!(arm.d, N);
                assert!(b.get(arm.pos.step(N, 1)).is_some());
                assert!(b.get(arm.pos.step(N, -1)).is_some());
            }
        }
        assert!(b.get(P(3, -3)).is_none() && b.get(P(0, 3)).is_none());
        let saved = b.occ.clone();
        space(&mut b, false);
        assert_eq!(b.occ, saved);
    }

    #[test]
    fn preserve_side_feeds_and_controlled_contacts() {
        let mut b = line();
        let id = b.occ[&P(3, -2)];
        b.entities[id].attrs["control_behavior"] = json!({});
        b.belt(P(0, 4), N).unwrap();
        b.tag(P(0, 4), "iron-gear-wheel");
        space(&mut b, false);
        assert_eq!(b.get(P(0, 2)).unwrap().name, STACK);
        assert_eq!(b.get(P(3, -2)).unwrap().name, BULK);
        assert_eq!(b.get(P(0, 3)).unwrap().d, E);
        assert_eq!(b.get(P(0, 4)).unwrap().d, N);
    }
}
