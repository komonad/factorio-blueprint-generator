//! Substitute physical supply networks for the production area's test ports.

use super::{
    array::Plant,
    header,
    junction::{east, span, spread},
    production::Network,
};
use crate::{
    board::*,
    catalog::data,
    plan::{Answer, Job, Plan},
    power,
    report::{self, Candidate},
};
use serde_json::{json, Value};
use std::collections::BTreeSet;

struct Backend {
    pins: Vec<(i32, String)>,
    origin: P,
    dim: P,
}

fn unplug(b: &mut Board) -> Answer<Backend> {
    let (lo, hi) = b.bounds();
    let mut pins = Vec::new();
    for &(p, ref k, out) in &b.ports {
        if out {
            continue;
        }
        if p.0 != lo.0 {
            return Err("制造区入口不在同一边".into());
        }
        pins.push((p.1 - lo.1, k.clone()));
    }
    pins.sort();
    let removed = b
        .entities
        .iter()
        .filter(|e| e.name == POWER || e.name == "roboport" || e.external() && e.pos.0 == lo.0)
        .map(|e| e.pos)
        .collect::<BTreeSet<_>>();
    b.wires.retain(|w| w[1] != 5);
    if b.wires.iter().any(|w| {
        [w[0], w[2]]
            .iter()
            .any(|id| removed.contains(&b.entities[id - 1].pos))
    }) {
        return Err("供给区接口参与控制电路".into());
    }
    b.remove_unwired(&removed);
    b.ports.retain(|(_, _, out)| *out);
    b.feeder_load.clear();
    for pts in b.pipes.values_mut().chain(b.terminals.values_mut()) {
        pts.retain(|p| !removed.contains(p));
    }
    b.reserved.clear();
    Ok(Backend {
        pins,
        origin: lo,
        dim: hi - lo,
    })
}

fn intake(b: &mut Board, plant: &Plant<'_>, y: i32) -> Answer<i32> {
    let slots = plant.positions(y);
    let n = slots.len() as i32;
    let start = (slots[0] + slots[slots.len() - 1] + 1 - n) / 2;
    let k = plant.net.feed;
    let source =
        (plant.net.machine_rate(plant.beacons) * n as f64 / data().belt_rate(k)).ceil() as i32;
    let offset = start + (n - source) / 2;
    let mut fan = Vec::new();
    for i in 0..source {
        let row = offset + i;
        let p = P(0, row);
        b.port(p, k, false)?;
        b.feeder_load
            .insert(p, plant.net.root.runs_s / source as f64);
        let first = P(1, row);
        let last = P(5, row);
        b.underground(first, last, E, 1)?;
        b.tag(first, k);
        b.tag(last, k);
        fan.push((row, start + (2 * i + 1) * n / (2 * source), k));
    }
    let x = 6 + span(&fan) + 1;
    spread(b, 6, x, &fan)?;
    let layers = super::junction::distribute(b, P(x, start), n, source, k)?;
    let lines = slots
        .into_iter()
        .enumerate()
        .map(|(i, end)| (start + i as i32, end, k))
        .collect::<Vec<_>>();
    let left = x + layers + span(&lines);
    spread(b, x + layers, left, &lines)?;
    Ok(left)
}

/// The pump bank passes the complete flow across each pressure boundary.
fn trunk(b: &mut Board, k: &str, q: f64, x: i32, y: i32, tail: i32) -> Answer<()> {
    let pumps = (q / crate::pipeline::PUMP_RATE).ceil() as i32;
    if pumps >= header::TOP - 2 {
        return Err("流体主干的并联泵超过可用通道".into());
    }
    let top = 1;
    b.port(P(0, top), k, false)?;
    let mut a = 1;
    let last = x + tail;
    let mut left = last;
    while left >= crate::pipeline::LIMIT {
        let stop = (a + crate::pipeline::LIMIT - 5).min(x - 6);
        if stop <= a {
            return Err("制造区内的流体网络需要单独分段".into());
        }
        east(b, top, a, stop, k)?;
        for offset in 0..pumps {
            let p = P(stop, top + offset);
            b.pipe(p, k)?;
            b.add("pump", p + P(2, 0), E, json!({}))?;
            b.tag(p + P(2, 0), k);
            b.pipe(p + P(3, 0), k)?;
        }
        a = stop + 4;
        left = last - a + 1;
    }
    // A pipe-to-ground exposes just one face. The elbow needs two.
    east(b, top, a, x + 1, k)?;
    let mut v = top + 1;
    while v < y {
        let z = (v + 10).min(y - 1);
        let last = (v + 2..=z)
            .rev()
            .find(|&r| b.get(P(x, r)).is_none() && b.get(P(x, r + 1)).is_none());
        if let Some(end) = last {
            b.underground(P(x, v), P(x, end), S, 3)?;
            for p in [P(x, v), P(x, end)] {
                b.tag(p, k);
                b.pipes.entry(k.into()).or_default().push(p);
            }
            v = end + 1;
        } else {
            b.pipe(P(x, v), k)?;
            v += 1;
        }
    }
    b.pipe(P(x, y), k)?;
    Ok(())
}

fn join(b: &mut Board, plant: &Plant<'_>, job: &Job, info: &Backend) -> Answer<P> {
    let solids = info
        .pins
        .iter()
        .filter(|(_, k)| !data().is_fluid(k))
        .map(|(_, k)| k.clone())
        .collect::<Vec<_>>();
    if solids.len() + 1 < info.pins.len() {
        return Err("当前回收区支持一条外部流体主干".into());
    }
    let n = solids.len() as i32;
    let lanes = header::Channels::new(&solids, &plant.net)?;
    let first_y = header::TOP + lanes.height + plant.head();
    let start = P(intake(b, plant, first_y)?, first_y);
    let supply = plant.build(b, job, start)?;
    let end = header::manifold(b, start.0 + plant.total_width(), &solids, &lanes, supply)?;
    let origin = P(
        end + info.pins.len() as i32 + 4,
        header::TOP + (header::PITCH * n - info.dim.1).max(0) / 2,
    );
    let mut lines = Vec::new();
    let mut idx = 0;
    for (dest, k) in &info.pins {
        let row = header::TOP + header::PITCH * idx + 2;
        let y = if data().is_fluid(k) {
            let y = row - 3;
            trunk(
                b,
                k,
                plant.net.factory.inputs_s[k],
                end,
                y,
                origin.0 - end + info.dim.0,
            )?;
            y
        } else {
            idx += 1;
            east(b, row, end, end + 1, k)?;
            row
        };
        lines.push((y, origin.1 + dest, k.as_str()));
    }
    spread(b, end + 1, origin.0 + 1, &lines)?;
    Ok(origin)
}

pub(crate) fn synthesize(
    job: &Job,
    plan: &Plan,
    trial: usize,
    solve: impl Fn(&Job, &Plan, usize) -> Answer<Candidate>,
) -> Answer<Candidate> {
    let net = Network::new(plan)?;
    let mut local = job.clone();
    local.raw = Some(net.factory.inputs_s.keys().cloned().collect());
    local.recycle_overflow = false;
    local.constraints.remove("construction");
    local
        .constraints
        .entry("minimum_input_belts".into())
        .or_insert(json!(true));
    if !local.design.contains_key("choices") {
        let choices = crate::synthesis::paired_rows(&local, &net.factory, trial)?;
        local.design.insert("choices".into(), Value::Array(choices));
    }
    let mut result = solve(&local, &net.factory, trial)?;
    let info = unplug(&mut result.b)?;
    let plant = Plant::new(job, net, trial)?;
    let mut b = Board::default();
    let origin = join(&mut b, &plant, job, &info)?;
    b.append(&result.b, origin - info.origin)?;
    let (_, size) = b.bounds();
    crate::pipeline::check(&b, crate::pipeline::LIMIT)?;
    power::construction(&mut b, size, job)?;
    power::install(&mut b, size, job, &plan.surface)?;
    b.open_spans()?;
    let metrics = report::estimate(&b, job, plan, &Value::Null);
    for p in plan.processes.iter().filter(|p| p.machine == "recycler") {
        let machines = b.entities.iter().filter(|e| e.recipe == p.recipe).count();
        let capacity = if p.recipe == plant.net.root.recipe {
            plant.net.machine_rate(plant.beacons) * machines as f64 / 2.
        } else {
            p.capacity(0) * machines as f64
        };
        result.loads.as_array_mut().ok_or("缺少回收机的负载记录")?.push(json!({"recipe":p.recipe,"machines":machines,"capacity_s":capacity,"runs_s":p.runs_s,"fraction":p.runs_s/capacity}));
    }
    result.b = b;
    result.metrics = metrics;
    result.replay = Value::Null;
    Ok(result)
}
