//! Split an existing discharge row at a cut between neighboring arms.
//! Each side and their union must fit the available machine time.
use super::clusters::{belt, discharge, HAND_USE};
use super::Block;
use crate::board::*;
use crate::catalog::data;
use crate::cell::Service;
use crate::plan::{Plan, EPS};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
struct Hand {
    x: i32,
    owner: P,
    limit: f64,
}

struct Cut {
    extra: Option<Hand>,
    edges: [(i32, i32); 2],
    loads: BTreeMap<P, f64>,
    pressure: f64,
}

impl Cut {
    fn rank(&self) -> (bool, u64, i32) {
        (
            self.extra.is_some(),
            self.pressure.to_bits(),
            self.edges.iter().map(|(a, z)| z - a).sum(),
        )
    }
}

/// A cut can split one machine's contacts. Reserve its simultaneous loads
/// once across both branches, even when either branch alone could use it all.
fn allocation(
    left: &[Hand],
    right: &[Hand],
    q: [f64; 2],
    unit: f64,
) -> Option<(f64, BTreeMap<P, f64>)> {
    let caps = [left, right].map(|hands| {
        let mut part = BTreeMap::<P, f64>::new();
        for h in hands {
            let a = part.entry(h.owner).or_default();
            *a = (*a + h.limit).min(unit);
        }
        part
    });
    let shared = caps[0].keys().copied().find(|k| caps[1].contains_key(k));
    let total = caps.each_ref().map(|m| m.values().sum::<f64>());
    let overlap = shared.map_or(0., |p| (caps[0][&p] + caps[1][&p] - unit).max(0.));
    let pressure = (q[0] / total[0])
        .max(q[1] / total[1])
        .max((q[0] + q[1]) / (total[0] + total[1] - overlap));
    if pressure > 1. + EPS {
        return None;
    }
    let mut assigned = BTreeMap::<P, f64>::new();
    for side in 0..2 {
        let independent = total[side] - shared.map_or(0., |p| caps[side][&p]);
        let exclusive = if shared.is_none() {
            q[side]
        } else {
            (pressure * independent).min(q[side])
        };
        let residual = q[side] - exclusive;
        if let Some(p) = shared {
            if residual > caps[side][&p] + EPS {
                return None;
            }
            *assigned.entry(p).or_default() += residual;
        }
        for (&p, &bound) in &caps[side] {
            if Some(p) != shared {
                assigned.insert(p, exclusive * bound / independent);
            }
        }
    }
    if assigned.values().any(|q| *q > unit + EPS || *q < EPS) {
        return None;
    }
    Some((pressure, assigned))
}

fn capacity(hand: &Entity, item: &str) -> f64 {
    let count = hand.attrs["override_stack_size"]
        .as_u64()
        .unwrap_or(16)
        .min(data().stack(item) as u64);
    crate::inserters::extract_capacity(count as usize) * HAND_USE
}

fn choose(places: &[Hand], free: &[Hand], qty: [f64; 2], unit: f64) -> Option<Cut> {
    let mut best = None::<Cut>;
    for extra in std::iter::once(None).chain(free.iter().copied().map(Some)) {
        if extra.is_some() && best.as_ref().is_some_and(|b| b.extra.is_none()) {
            break;
        }
        let mut points = places.to_vec();
        points.extend(extra);
        points.sort_by_key(|h| h.x);
        for split in 1..points.len() {
            let (left, right) = points.split_at(split);
            let l = *left.last()?;
            let r = right[0];
            if extra.is_some_and(|e| e.owner != l.owner || e.owner != r.owner) {
                continue;
            }
            let Some((pressure, loads)) = allocation(left, right, qty, unit) else {
                continue;
            };
            let edges = [(left[0].x, l.x), (r.x, right.last()?.x)];
            let cut = Cut {
                extra,
                edges,
                loads,
                pressure,
            };
            if best.as_ref().is_none_or(|b| cut.rank() < b.rank()) {
                best = Some(cut);
            }
        }
    }
    best
}

pub(super) fn distribute(plan: &Plan, block: &Block, rates: &[f64], mode: usize) -> Option<Block> {
    let c = &block.cell;
    let [out] = c.outputs.as_slice() else {
        return None;
    };
    let &[a, b] = rates else { return None };
    let item = &out.name;
    if out.pin.d != E
        || !c.board.wires.is_empty()
        || !c.board.tails.is_empty()
        || (a + b - out.rate).abs() > EPS
        || rates
            .iter()
            .any(|q| !q.is_finite() || *q <= 0. || *q > data().belt_rate(item) / 2. + EPS)
    {
        return None;
    }
    let services = c.demands();
    let [load] = services.as_slice() else {
        return None;
    };
    let op = plan.processes.get(load.step)?;
    let output = *op.outputs.get(item)?;
    let factor = load.required / out.rate;
    let unit = op.capacity(8) * output / (factor * output).max(1.06);
    let y = out.pin.p.1;
    let mut existing = Vec::new();
    let mut free = Vec::new();
    for &center in &load.centers {
        let e = c.board.get(center)?;
        if e.recipe != op.recipe {
            return None;
        }
        for P(x, _) in e.tiles().filter(|p| p.1 == y - 2) {
            let pin = P(x, y);
            let at = P(x, y - 1);
            let row = c.board.get(pin);
            let belt_ok = row.is_some_and(|e| e.name == TURBO && e.d == E);
            let blocked = c.board.reserved.contains(&pin) || c.board.reserved.contains(&at);
            match c.board.get(at) {
                Some(h) if h.name == STACK && h.d == N && belt_ok && !blocked => {
                    existing.push(Hand {
                        x,
                        owner: center,
                        limit: capacity(h, item),
                    })
                }
                Some(h) if h.name.ends_with("inserter") && h.d == N => return None,
                None if !blocked && (row.is_none() || belt_ok) => free.push(Hand {
                    x,
                    owner: center,
                    limit: crate::inserters::extract_capacity(data().stack(item).min(16))
                        * HAND_USE,
                }),
                _ => {}
            }
        }
    }
    let first = existing.iter().map(|h| h.x).min()?;
    let last = existing.iter().map(|h| h.x).max()?;
    if last != out.pin.p.0
        || (first..=last).any(|x| {
            !c.board
                .get(P(x, y))
                .is_some_and(|e| e.name == TURBO && e.d == E)
        })
    {
        return None;
    }
    let mut best = None::<(Cut, bool)>;
    if mode < 2 {
        free.clear();
    }
    for reverse in [false, true] {
        if let Some(cut) = choose(
            &existing,
            &free,
            if reverse { [b, a] } else { [a, b] },
            unit,
        ) {
            if best.as_ref().is_none_or(|(v, _)| cut.rank() < v.rank()) {
                best = Some((cut, reverse));
            }
        }
    }
    let (cut, reverse) = best?;
    let mut result = block.clone();
    let board = &mut result.cell.board;
    let [(x0, x1), (x2, x3)] = cut.edges;
    if let Some(h) = cut.extra {
        discharge(board, P(h.x, y - 1), S, item, h.limit)?;
        existing.push(h);
    }
    // No circuit wires or tail markers refer to this row, so its interior
    // tiles can be removed and the spatial index rebuilt in entity order.
    board
        .entities
        .retain(|e| !(e.pos.1 == y && e.pos.0 > x1 && e.pos.0 < x2 && e.name == TURBO));
    board.occ.clear();
    for (id, e) in board.entities.iter().enumerate() {
        board.occ.extend(e.tiles().map(|p| (p, id)));
    }
    board.reserved.remove(&out.pin.next());
    let mut ends = [Pin::new(P(x0, y), W), Pin::new(P(x3, y), E)];
    for ((lo, hi), pin) in cut.edges.into_iter().zip(ends) {
        if board.get(pin.next()).is_some() {
            return None;
        }
        for x in lo..=hi {
            let p = P(x, y);
            if let Some(&id) = board.occ.get(&p) {
                if board.entities[id].name != TURBO {
                    return None;
                }
                board.entities[id].d = pin.d;
            } else {
                belt(board, p, pin.d, item)?;
            }
        }
    }
    if reverse {
        ends.reverse();
    }
    result.cell.outputs.clear();
    for (pin, &q) in ends.into_iter().zip(rates) {
        result.outlet(item, q, pin);
    }
    result
        .cell
        .board
        .hands
        .retain(|(used, _)| !used.iter().any(|p| p.1 == y - 1));
    result.cell.services = cut
        .loads
        .into_iter()
        .map(|(p, q)| Service {
            step: load.step,
            centers: vec![p],
            required: q * factor,
        })
        .collect();
    let left = existing
        .iter()
        .filter(|h| h.x <= x1)
        .map(|h| h.owner)
        .collect::<BTreeSet<_>>();
    let right = existing
        .iter()
        .filter(|h| h.x >= x2)
        .map(|h| h.owner)
        .collect::<BTreeSet<_>>();
    if left.is_disjoint(&right) {
        let branch = if reverse { [b, a] } else { [a, b] };
        result.cell.services = [left, right]
            .into_iter()
            .zip(branch)
            .map(|(centers, q)| Service {
                step: load.step,
                centers: centers.into_iter().collect(),
                required: q * factor,
            })
            .collect();
    }
    result.details["opposed"] = json!(rates);
    result.details["extra_hand"] = json!(cut.extra.is_some());
    result.finish().ok()
}
