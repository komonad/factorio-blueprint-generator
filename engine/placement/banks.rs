//! Assign one consecutive left-edge interval per solid and one separated
//! tile per raw fluid. Candidate splitter plans constrain the legal starts.

use super::{
    manifold::{self, Network},
    Answer, Board, Endpoint, Graph, Link, Pin, Plan, P,
};
use crate::board::E;
use crate::catalog::data;
use crate::plan::EPS;
use std::collections::{BTreeMap, BTreeSet};

struct Bank {
    item: String,
    liquid: bool,
    center: f64,
    width: usize,
    costs: Vec<f64>,
    targets: Vec<Endpoint>,
    rates: Vec<f64>,
    networks: Vec<Network>,
}

fn median(pts: &[P]) -> f64 {
    let mut ys = pts.iter().map(|v| v.1).collect::<Vec<_>>();
    ys.sort_unstable();
    f64::from(ys[ys.len() / 2] + ys[(ys.len() - 1) / 2]) / 2.
}

#[derive(Clone)]
struct Order {
    cost: f64,
    path: Vec<(usize, i32)>,
}

#[derive(Default)]
struct Row {
    ids: BTreeMap<(usize, bool), usize>,
    states: Vec<((usize, bool), Order)>,
}

impl Row {
    fn relax(&mut self, key: (usize, bool), prev: &Order, step: Option<(usize, i32, f64)>) {
        let cost = prev.cost + step.map_or(0., |v| v.2);
        if !cost.is_finite() {
            return;
        }
        let id = *self.ids.entry(key).or_insert(self.states.len());
        if id < self.states.len() && self.states[id].1.cost <= cost {
            return;
        }
        let mut path = prev.path.clone();
        if let Some((i, y, _)) = step {
            path.push((i, y));
        }
        let next = (key, Order { cost, path });
        if id == self.states.len() {
            self.states.push(next)
        } else {
            self.states[id] = next
        }
    }
}

/// The state records placed intervals and whether the previous tile is a
/// fluid. Large instances use the median ordering with optimized spacing.
fn arrange(banks: &[Bank], height: usize) -> Answer<Vec<i32>> {
    if banks.is_empty() {
        return Ok(vec![]);
    }
    let sequential = banks.len() > 10;
    let limit = if sequential {
        banks.len()
    } else {
        (1 << banks.len()) - 1
    };
    let mut rows = (0..=height).map(|_| Row::default()).collect::<Vec<_>>();
    rows[0].relax(
        (0, false),
        &Order {
            cost: 0.,
            path: Vec::new(),
        },
        None,
    );
    for y in 0..height {
        for ((mask, wet), prev) in std::mem::take(&mut rows[y]).states {
            rows[y + 1].relax((mask, false), &prev, None);
            if mask == limit {
                continue;
            }
            let ids = if sequential {
                mask..mask + 1
            } else {
                0..banks.len()
            };
            for id in ids {
                let bank = &banks[id];
                if (!sequential && mask & (1 << id) != 0)
                    || (bank.liquid && wet)
                    || y + bank.width > height
                {
                    continue;
                }
                let next = if sequential {
                    mask + 1
                } else {
                    mask | (1 << id)
                };
                rows[y + bank.width].relax(
                    (next, bank.liquid),
                    &prev,
                    Some((id, y as i32, bank.costs[y])),
                );
            }
        }
    }
    let best = rows
        .pop()
        .unwrap()
        .states
        .into_iter()
        .filter(|((mask, _), _)| *mask == limit)
        .map(|(_, order)| order)
        .min_by(|a, b| a.cost.total_cmp(&b.cost))
        .ok_or("入口列放不下全部传送带与流体接口")?;
    let mut starts = vec![0; banks.len()];
    for (i, y) in best.path {
        starts[i] = y;
    }
    Ok(starts)
}

pub(super) struct InletPolicy<'a> {
    pub inlets: &'a BTreeMap<String, usize>,
    pub balanced: &'a BTreeSet<String>,
    pub reserve: Option<f64>,
    pub weight: f64,
}

pub(super) fn connect(
    g: &Graph,
    plan: &Plan,
    b: &mut Board,
    size: P,
    offsets: &[P],
    policy: InletPolicy<'_>,
) -> Answer<Vec<Link>> {
    let InletPolicy {
        inlets,
        balanced,
        reserve,
        weight,
    } = policy;
    let mut links = g
        .edges
        .iter()
        .map(|&(a, z)| {
            let src = g.source(a);
            let dst = g.sink(z);
            Link {
                from: src.pin.shift(offsets[a.owner]),
                to: dst.pin.shift(offsets[z.owner]),
                item: src.name.clone(),
                rate: src.rate,
            }
        })
        .collect::<Vec<_>>();
    let mut items = BTreeMap::<String, Vec<Endpoint>>::new();
    for &p in &g.external {
        items.entry(g.sink(p).name.clone()).or_default().push(p);
    }
    let pin = |z: Endpoint| g.sink(z).pin.shift(offsets[z.owner]);
    let mut banks = Vec::new();
    let height = size.1 as usize;
    for (item, mut targets) in items {
        targets.sort_by_key(|&p| {
            let P(x, y) = pin(p).p;
            (y, x)
        });
        let points = targets.iter().map(|&z| pin(z).p).collect::<Vec<_>>();
        let width = targets.len();
        if width > height {
            return Err(format!("{item} 的入口超过工厂宽度"));
        }
        let cap = data().belt_rate(&item);
        let count = inlets.get(&item).copied().unwrap_or(width);
        let mut plans = vec![];
        let rate = |z: Endpoint| g.sink(z).rate * 240. / cap;
        if count < width {
            let tight = balanced.contains(&item);
            if tight {
                let mut light = targets
                    .iter()
                    .enumerate()
                    .filter(|&(_, p)| rate(*p) <= 120. + EPS)
                    .map(|(i, _)| i);
                if let (Some(i), None) = (light.next(), light.next()) {
                    let t = targets.remove(i);
                    targets.insert(if i * 2 < width { 0 } else { width - 1 }, t);
                }
            }
            let demand = targets.iter().copied().map(rate).collect::<Vec<_>>();
            let (order, candidates) =
                manifold::ordered(&demand, count, if tight { None } else { reserve })
                    .map_err(|s| format!("{item} {s}"))?;
            targets = order.into_iter().map(|i| targets[i]).collect();
            plans = candidates;
        }
        let rates = targets.iter().copied().map(rate).collect();
        let costs = (0..=height - width)
            .map(|y| {
                if !plans.is_empty() && !plans.iter().any(|v| v.fits(b, y as i32)) {
                    return f64::INFINITY;
                }
                points
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        f64::from((y as i32 + i as i32 - p.1).abs())
                            * (1. + weight * 12. / f64::from(p.0.max(2)))
                    })
                    .sum()
            })
            .collect();
        banks.push(Bank {
            item,
            liquid: false,
            width,
            center: median(&points),
            costs,
            targets,
            rates,
            networks: plans,
        });
    }
    // Network ordering follows the logical graph even when placement orders
    // cells by their vertical contours for deterministic entity numbering.
    b.terminals.clear();
    for (i, block) in g.blocks.iter().enumerate() {
        for (k, pts) in &block.cell.board.terminals {
            b.terminals
                .entry(k.clone())
                .or_default()
                .extend(pts.iter().map(|&p| p + offsets[i]));
        }
    }
    for (item, pts) in &b.terminals {
        if !plan.inputs_s.contains_key(item) || pts.is_empty() {
            continue;
        }
        let center = median(pts);
        let costs = (0..height)
            .map(|i| 0.7 * (i as f64 - center).abs())
            .collect();
        banks.push(Bank {
            item: item.clone(),
            liquid: true,
            width: 1,
            center,
            costs,
            targets: Vec::new(),
            rates: Vec::new(),
            networks: Vec::new(),
        });
    }
    banks.sort_by(|a, b| a.center.total_cmp(&b.center));
    let starts = arrange(&banks, height)?;
    let mut ordered = banks.iter().zip(starts).collect::<Vec<_>>();
    ordered.sort_by_key(|(bank, _)| (!bank.liquid, &bank.item));
    for (bank, y) in ordered {
        let k = &bank.item;
        if bank.liquid {
            let id = b.port(P(0, y), k, false)?;
            if plan
                .processes
                .iter()
                .any(|proc| proc.outputs.contains_key(k))
            {
                b.entities[id].attrs["infinity_settings"]["percentage"] = serde_json::json!(0.5);
            }
            continue;
        }
        let origins = if bank.networks.is_empty() {
            let mut origins = Vec::new();
            for i in 0..bank.width {
                let p = P(0, y + i as i32);
                b.port(p, k, false)?;
                origins.push(Pin::new(p, E));
            }
            origins
        } else {
            let plan = bank
                .networks
                .iter()
                .find(|n| n.fits(b, y))
                .ok_or_else(|| format!("{k} 入口没有可行的分流网络"))?;
            let mut shared = Vec::new();
            if balanced.contains(k) {
                shared.extend(bank.targets.iter().map(|&endpoint| {
                    let block = &g.blocks[endpoint.owner];
                    !super::topology::junction(block.kind)
                        && block.cell.outputs.iter().any(|port| &port.name == k)
                }));
            }
            plan.place(b, k, y, &bank.rates, &shared)?
        };
        for (&p, from) in bank.targets.iter().zip(origins) {
            links.push(Link {
                from,
                to: pin(p),
                item: k.clone(),
                rate: g.sink(p).rate,
            });
        }
    }
    for x in [0, size.0 - 1] {
        b.reserved.extend((0..size.1).map(|y| P(x, y)));
    }
    Ok(links)
}
