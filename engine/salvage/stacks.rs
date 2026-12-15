//! Inventory-controlled extraction of complete stacks from mixed products.

use super::junction::east;
use crate::{
    board::*,
    catalog::Map,
    inserters::hand_capacity,
    plan::{Answer, Process},
};
use serde_json::{json, Value};

pub(super) const SPLIT_END: i32 = 14;

/// Partition material names by traffic. One selector owns each item so that
/// simultaneous swings cannot consume the same inventory reservation.
fn owners(op: &Process) -> Map<usize> {
    let mut order = op.outputs.iter().collect::<Vec<_>>();
    order.sort_by(|a, b| b.1.total_cmp(a.1));
    let mut load = [0.0f64; 3];
    let mut owners = Map::new();
    for (k, &q) in order {
        let i = (0..3).min_by(|&a, &b| load[a].total_cmp(&load[b])).unwrap();
        load[i] += q;
        owners.insert(k.clone(), i);
    }
    owners
}

fn selectors(owners: &Map<usize>) -> [Value; 3] {
    let ready = 1 - hand_capacity(STACK) as i32;
    [0, 1, 2].map(|i| {
        let filters = owners
            .iter()
            .enumerate()
            .map(|(idx, (k, &owner))| {
                let count = if owner == i { ready } else { -i32::MAX };
                json!({"index":idx+1,"name":k,"quality":"normal","comparator":"=","count":count})
            })
            .collect::<Vec<_>>();
        json!({"control_behavior":{"sections":{"sections":[{"index":1,"filters":filters}]}}})
    })
}

pub(super) fn bias(op: &Process) -> Value {
    let names = op.outputs.keys().map(|k| (k.clone(), 0)).collect();
    selectors(&names).into_iter().next().unwrap()
}

/// Place a beacon row through the common service interval of successive
/// machines. A machine tile can be three tiles beyond the beacon footprint.
pub(super) fn support(b: &mut Board, op: &Process, count: usize) -> Answer<()> {
    if count == 0 {
        return Ok(());
    }
    let mut machines = b
        .entities
        .iter()
        .filter(|e| e.recipe == op.recipe)
        .peekable();
    let first = machines.peek().ok_or("回收列缺少工作面")?;
    let left = first.pos.0 - first.size.0 / 2;
    let mut faces = machines
        .map(|e| {
            let top = e.pos.1 - e.size.1 / 2;
            (top, top + e.size.1 - 1)
        })
        .collect::<Vec<_>>();
    faces.sort_unstable();
    let cols = (0..count)
        .map(|i| left - 1 + 3 * i as i32)
        .collect::<Vec<_>>();
    let mut open = faces.as_slice();
    while let Some(&(top, bottom)) = open.first() {
        let (n, y) = (top - 4..=bottom + 4)
            .filter(|&y| {
                cols.iter().all(|&x| {
                    square(P(x, y), 3).all(|p| !b.occ.contains_key(&p) && !b.reserved.contains(&p))
                })
            })
            .map(|y| (open.partition_point(|&(a, _)| a <= y + 4), y))
            .min_by_key(|&(n, y)| (std::cmp::Reverse(n), (2 * y - top - open[n - 1].1).abs(), y))
            .ok_or("回收机工作面没有可用插件塔位置")?;
        for &x in &cols {
            b.beacon(P(x, y))?;
        }
        open = &open[n..];
    }
    Ok(())
}

/// Only the inlet arms observe backpressure. The outlet must remain able
/// to drain the bin while any product exceeds the inventory threshold.
pub(super) fn buffered_intake(
    b: &mut Board,
    op: &Process,
    feed: &str,
    chute: P,
    start: P,
    d: u8,
    contacts: i32,
) -> Answer<usize> {
    // Reserve half the slots for in-flight ingredients, stochastic outputs
    // and partially filled stacks when a downstream belt stops.
    let slots = 48 / (2 * op.outputs.len().max(1));
    let min_stack = op
        .outputs
        .keys()
        .map(|k| crate::catalog::data().stack(k))
        .min()
        .unwrap_or(0);
    let threshold = (slots * min_stack).min(4 * hand_capacity(STACK));
    if threshold < hand_capacity(STACK) {
        return Err(format!("{} 的分拣缓存无法容纳整手物料", op.recipe));
    }
    let gate = json!({"control_behavior":{"circuit_enabled":true,"circuit_condition":{
        "first_signal":{"type":"virtual","name":"signal-everything"},
        "comparator":"<","constant":threshold
    }}});
    let bin = b.add("steel-chest", chute, N, json!({}))?;
    let mut prev = bin;
    for x in (0..contacts).rev() {
        let p = start + P(x, 0);
        let pickup = b.add(BULK, p, d, gate.clone())?;
        b.wire(prev, pickup, 1);
        prev = pickup;
        b.tag(p, feed);
    }
    for k in op.outputs.keys() {
        b.tag(chute, k);
    }
    Ok(bin)
}

pub(super) struct Discharge {
    pub end: P,
    pub crossings: Vec<(P, i32)>,
}

pub(super) fn discharge(
    b: &mut Board,
    base: P,
    op: &Process,
    feed: &str,
    beacons: usize,
    routing: Option<&Map<usize>>,
) -> Answer<Discharge> {
    let mut crossings = Vec::new();
    let contacts = super::production::pickups(op, beacons, 3).count;
    // Keeping the pickups at the leading edge minimizes the inlet and
    // leaves adjacent empty cells for a through belt to emerge and dive.
    let first = 2;
    east(b, base.1, base.0, base.0 + first + contacts, feed)?;
    let circuits = selectors(routing.unwrap_or(&owners(op)));
    for s in [-1, 1] {
        let d = if s < 0 { S } else { N };
        let q = base + P(4, if s < 0 { -2 } else { 3 });
        b.machine(op, q, E)?;
        let chute = q + P(2, -1);
        let bin = buffered_intake(b, op, feed, chute, base + P(first, s), d, contacts)?;
        for (i, (p, dir)) in [
            (chute + P(1, 0), W),
            (chute + P(0, s), d),
            (chute - P(0, s), d ^ 2),
        ]
        .into_iter()
        .enumerate()
        {
            let arm = b.add(
                STACK,
                p,
                dir,
                json!({"use_filters":true,"control_behavior":{"circuit_set_filters":true}}),
            )?;
            let at = if i == 2 {
                base + P(7, s)
            } else {
                // Fill the short edge of the machine before using the feed face.
                (1..=3)
                    .map(|offset| base + P(first - 1, offset * s))
                    .chain((first + contacts..6).rev().map(|x| base + P(x, s)))
                    .find(|p| b.get(*p).is_none() && !b.reserved.contains(p))
                    .ok_or("分拣信号没有空闲的接线位置")?
            };
            let bias = b.add("constant-combinator", at, N, circuits[i].clone())?;
            if let Some(choices) = routing {
                for (k, _) in choices.iter().filter(|(_, n)| **n == i) {
                    b.tag(p, k)
                }
            }
            b.wire(bin, arm, 1);
            b.wire(bias, arm, 2);
        }
        let edge = chute + P(0, 2 * s);
        let split = routing.is_some();
        let end = if split { 13 } else { 8 };
        if split {
            b.belt(edge, E)?;
            let from = edge + P(1, 0);
            crossings.push((from, base.0 + end - from.0));
        } else {
            east(b, edge.1, edge.0, base.0 + end, "")?;
        }
        for i in 1..=(edge.1 - base.1).abs() {
            b.belt(base + P(end, s * i), d)?;
        }
        if split {
            for i in 1..=(chute.1 - base.1).abs() {
                b.belt(base + P(8, s * i), d)?;
            }
        }
    }
    if routing.is_some() {
        b.belt(base + P(6, -1), S)?;
        b.belt(base + P(6, 0), E)?;
        b.underground(base + P(7, 0), base + P(10, 0), E, 1)?;
        b.belt(base + P(8, 0), E)?;
        east(b, base.1, base.0 + 12, base.0 + SPLIT_END, "")?;
        Ok(Discharge {
            end: base + P(SPLIT_END, 0),
            crossings,
        })
    } else {
        b.belt(base + P(6, -1), S)?;
        east(b, base.1, base.0 + 6, base.0 + 9, "")?;
        Ok(Discharge {
            end: base + P(9, 0),
            crossings,
        })
    }
}
