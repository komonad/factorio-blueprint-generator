//! Size externally supplied perishable queues on the routed belt network.

use crate::board::{Board, Entity, LOAD, P};
use crate::catalog::{data, Map};
use crate::plan::{Plan, EPS};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn set_depth(e: &mut Entity, layers: f64, full: usize) {
    let wanted = (layers - EPS).ceil().max(1.) as usize;
    if wanted < full {
        e.attrs["belt_stack_size_override"] = json!(wanted);
    } else if let Some(attrs) = e.attrs.as_object_mut() {
        attrs.remove("belt_stack_size_override");
    }
}

fn pickups(b: &Board, plan: &Plan, machines: &Map<usize>, item: &str) -> BTreeMap<P, f64> {
    let rates: BTreeMap<_, _> = plan
        .processes
        .iter()
        .filter_map(|op| {
            let n = *machines.get(&op.recipe)?;
            let rate = op.inputs.get(item)? * op.runs_s / n.max(1) as f64;
            Some((op.recipe.as_str(), rate))
        })
        .collect();
    let mut contacts = BTreeMap::<P, (f64, Vec<P>)>::new();
    for e in &b.entities {
        if !e.name.ends_with("inserter") || !e.cargo.iter().any(|k| k == item) {
            continue;
        }
        let reach = if e.name == "long-handed-inserter" {
            2
        } else {
            1
        };
        let Some(machine) = b.get(e.pos.step(e.d, -reach)) else {
            continue;
        };
        if let Some(&rate) = rates.get(machine.recipe.as_str()) {
            contacts
                .entry(machine.pos)
                .or_insert_with(|| (rate, Vec::new()))
                .1
                .push(e.pos.step(e.d, reach));
        }
    }
    let mut demand = BTreeMap::new();
    for (total, points) in contacts.into_values() {
        let rate = total / points.len() as f64;
        for p in points {
            *demand.entry(p).or_default() += rate;
        }
    }
    demand
}

#[derive(Clone, Copy)]
struct Segment {
    p: P,
    parent: usize,
    length: i32,
    rate: f64,
    age: f64,
}

#[derive(Default)]
struct Queue {
    /// Estimated maximum residence time in seconds at a belt stack height of one.
    age: f64,
    /// Stack height needed to carry the projected peak flow on every segment.
    layers: f64,
}

fn routed(
    b: &Board,
    item: &str,
    inlet: P,
    tunnels: &BTreeMap<P, P>,
    pickups: &BTreeMap<P, f64>,
) -> Queue {
    let mut points = vec![Segment {
        p: inlet,
        parent: 0,
        length: 1,
        rate: 0.,
        age: 0.,
    }];
    let mut visited = BTreeSet::from([inlet]);
    let mut i = 0;
    while i < points.len() {
        let p = points[i].p;
        let e = b.get(p).unwrap();
        let mut push = |to: P, length: i32| {
            if visited.contains(&to) {
                return;
            }
            let Some(next) = b.get(to) else { return };
            if !(next.name.ends_with("belt") || next.name.ends_with("splitter"))
                || (!next.cargo.is_empty() && !next.cargo.iter().any(|k| k == item))
            {
                return;
            }
            visited.insert(to);
            points.push(Segment {
                p: to,
                parent: i,
                length,
                rate: pickups.get(&to).copied().unwrap_or_default(),
                age: 0.,
            });
        };
        if let Some(&to) = tunnels.get(&p) {
            push(to, p.distance(to));
        } else if e.name.ends_with("splitter") {
            for lane in e.tiles() {
                push(lane.step(e.d, 1), 1);
            }
        } else {
            push(p.step(e.d, 1), 1);
        }
        i += 1;
    }
    // Reversing the traversal accumulates each consumer once, including when
    // two arms draw from the same belt or splitter outputs later reconverge.
    for i in (1..points.len()).rev() {
        let child = points[i];
        points[child.parent].rate += child.rate;
    }
    let mut result = Queue::default();
    let db = data();
    for i in 0..points.len() {
        let seg = points[i];
        if seg.rate <= EPS {
            continue;
        }
        let e = b.get(seg.p).unwrap();
        // A mixed belt reserves one lane per material. Each lane carries
        // four slots per tile, including the hidden part of a tunnel.
        let lanes = if e.cargo.len() > 1 { 1. } else { 2. };
        let slots = 4. * lanes;
        let speed = e
            .name
            .split_once('-')
            .and_then(|(tier, _)| db.belts.get(tier))
            .map_or_else(
                || db.belt_rate(item) / db.stack(item).min(4) as f64 / 480.,
                |belt| belt.speed,
            );
        let age = points[seg.parent].age + slots * seg.length as f64 / seg.rate;
        points[i].age = age;
        result.age = result.age.max(age);
        result.layers = result.layers.max(seg.rate / (slots * speed * 60.));
    }
    result
}

pub(crate) fn limit_routed_inventory(b: &mut Board, plan: &Plan, machines: &Map<usize>) {
    let db = data();
    let mut sources = BTreeMap::<_, Vec<_>>::new();
    for (id, e) in b.entities.iter().enumerate() {
        if e.name != LOAD || e.attrs["type"] != "output" {
            continue;
        }
        for name in &e.cargo {
            if db.spoil_ticks.contains_key(name) && db.stack(name) > 1 {
                sources.entry(name.clone()).or_default().push(id);
            }
        }
    }
    if sources.is_empty() {
        return;
    }
    let tunnels = b
        .tunnels
        .iter()
        .filter(|t| t.layer != 3)
        .map(|t| (t.a, t.b))
        .collect();
    for (item, ids) in sources {
        let demand = pickups(b, plan, machines, &item);
        let full = db.stack(&item).min(4);
        let shelf = db.spoil_ticks[&item] as f64 / 60.;
        for id in ids {
            let p = b.entities[id].pos;
            let queue = routed(b, &item, p, &tunnels, &demand);
            if queue.age > 0. {
                let layers = if queue.age * full as f64 > shelf {
                    queue.layers
                } else {
                    full as f64
                };
                set_depth(&mut b.entities[id], layers, full);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{BULK, E, N};
    use crate::plan::{for_layout, Job};

    #[test]
    fn a_slow_splitter_outlet_collects_its_own_underground_queue() {
        let mut b = Board::default();
        let item = "nutrients";
        let start = P(0, 0);
        b.port(start, item, false).unwrap();
        b.belt(P(1, 0), E).unwrap();
        b.add("turbo-splitter", P(2, 1), E, json!({})).unwrap();
        b.belt(P(3, 0), E).unwrap();
        b.underground(P(3, 1), P(11, 1), E, 7).unwrap();
        let tunnels = BTreeMap::from([(P(3, 1), P(11, 1))]);
        let demand = BTreeMap::from([(P(3, 0), 20.), (P(11, 1), 0.5)]);
        let q = routed(&b, item, start, &tunnels, &demand);
        let common = 3. * 8. / 20.5;
        let branch = 9. * 8. / 0.5;
        assert!((q.age - common - branch).abs() < EPS);
        assert!(q.age * 4. > 300. && q.layers <= 1.);
    }

    #[test]
    fn a_mixed_express_lane_sets_the_minimum_viable_stack() {
        let mut b = Board::default();
        let start = P(0, 0);
        let id = b.port(start, "nutrients", false).unwrap();
        let hand = P(1, 0);
        b.add("express-transport-belt", hand, E, json!({})).unwrap();
        b.tag(hand, "nutrients");
        b.tag(hand, "bioflux");
        let q = routed(
            &b,
            "nutrients",
            start,
            &BTreeMap::new(),
            &BTreeMap::from([(hand, 24.)]),
        );
        assert!((q.age - (8. + 4.) / 24.).abs() < EPS);
        set_depth(&mut b.entities[id], q.layers, 4);
        assert_eq!(b.entities[id].attrs["belt_stack_size_override"], 2);
    }

    #[test]
    fn only_the_inlet_feeding_a_long_detour_needs_a_limit() {
        let job = Job::parse(include_str!("../../examples/gleba.json")).unwrap();
        let mut plan = for_layout(&job).unwrap();
        let op = &mut plan.processes[0];
        let item = "nutrients";
        op.runs_s = 2. / op.inputs[item];
        let machines = Map::from([(op.recipe.clone(), 2)]);
        let mut b = Board::default();
        for y in [0, 10] {
            b.port(P(0, y), item, false).unwrap();
            b.machine(op, P(2, y + 3), N).unwrap();
            b.add(BULK, P(2, y + 1), N, json!({})).unwrap();
            b.tag(P(2, y + 1), item);
        }
        b.belt(P(1, 0), E).unwrap();
        b.belt(P(2, 0), E).unwrap();
        b.belt(P(1, 10), N).unwrap();
        for y in (6..10).rev() {
            b.belt(P(1, y), N).unwrap();
        }
        b.belt(P(1, 5), E).unwrap();
        for y in 5..=10 {
            b.belt(P(2, y), crate::board::S).unwrap();
        }
        limit_routed_inventory(&mut b, &plan, &machines);
        assert!(b.get(P(0, 0)).unwrap().attrs["belt_stack_size_override"].is_null());
        assert_eq!(
            b.get(P(0, 10)).unwrap().attrs["belt_stack_size_override"],
            1
        );
    }
}
