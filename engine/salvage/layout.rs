//! The recovery floor and manufacturing cells share one routing and power graph.

use super::{
    array::Plant,
    junction::{feed, rise},
    production::Network,
};
use crate::{
    board::*,
    catalog::data,
    flow::{self, Bus},
    plan::{Answer, Job, Plan},
    report::{self, Candidate},
};
use serde_json::{json, Value};

fn intake(b: &mut Board, plant: &Plant<'_>, y: i32, slots: &[i32]) -> Answer<i32> {
    let n = slots.len() as i32;
    let start = (slots[0] + slots[slots.len() - 1] + 1 - n) / 2;
    let k = plant.net.feed;
    let source = (plant.net.root.runs_s / data().belt_rate(k)).ceil() as i32;
    let left = feed(b, slots, source, k, plant.net.root.runs_s)?;
    for (i, liquid) in plant
        .net
        .factory
        .inputs_s
        .keys()
        .filter(|k| data().is_fluid(k))
        .enumerate()
    {
        let row = if plant.faces == 1 {
            (y / 2).min(start - 2)
        } else {
            start - 2
        } - i as i32 * 2;
        b.port(P(0, row), liquid, false)?;
        b.pipe(P(1, row), liquid)?;
    }
    Ok(left)
}

fn assemble(job: &Job, plant: &mut Plant<'_>, trial: usize) -> Answer<Candidate> {
    let demand = &plant.net.factory;
    let mut graph = crate::synthesis::unfed(job, demand, trial)?;
    crate::discharge::stage(&mut graph, job, demand)?;
    let producers = graph.blocks.len();
    let mut placed = demand.clone();
    plant.processors(&mut graph, &mut placed.inputs_s)?;
    let clearance = job.floor.get("aisle").and_then(Value::as_i64).unwrap_or(5) as i32;
    let mut p = crate::placement::open(job, &placed, &mut graph, trial, plant.sources(clearance))?;
    let height = p.size.1 + clearance + 2;
    let mut b = Board::default();
    let top = plant.top();
    plant.arrange(&graph, &p.offsets, p.size.0 - plant.total_width() - 1);
    let mut front = Board::default();
    let (mut supply, slots) = plant.build(&mut front, height)?;
    let start = intake(&mut b, plant, height, &slots)?;
    let shift = P(start, 0);
    b.append(&front, shift)?;
    for pin in supply.values_mut().flatten() {
        *pin = *pin + shift;
    }
    let right = (start + plant.total_width() + 1).max(p.size.0);
    let by = P(right - p.size.0, top + 2);
    let size = P(right, b.bounds().1 .1.max(top + height));
    b.append(&p.b, by)?;
    for offset in &mut p.offsets {
        *offset = *offset + by;
    }
    for link in &mut p.links {
        link.from = link.from.shift(by);
        link.to = link.to.shift(by);
    }
    let mut bus = Bus::default();
    for &z in &graph.external {
        bus.add(graph.sink(z).clone(), p.offsets[z.owner], false)
    }
    for &a in &graph.supply {
        bus.add(graph.source(a).clone(), p.offsets[a.owner], true);
    }
    for (k, points) in supply {
        let sinks = bus
            .sinks
            .get(&k)
            .ok_or_else(|| format!("缺少 {k} 的消耗端"))?;
        let q = sinks.iter().map(|v| v.rate).sum::<f64>() / points.len() as f64;
        for pin in points {
            let (d, row) = if pin.1 < top {
                (S, top - 1)
            } else {
                (N, top + height)
            };
            rise(&mut b, pin.step(d, 1), row, &k, d)?;
            bus.add(Flow::new(&k, q, P(pin.0, row), d), P(0, 0), true);
        }
    }
    let routes = flow::distributed(bus, &mut b, size, &p.links)?;
    p.links.extend(routes);
    p.b = b;
    p.size = size;
    let cells = graph
        .blocks
        .into_iter()
        .take(producers)
        .map(|block| block.cell)
        .collect();
    let draft = crate::floor::Draft {
        b: p.b,
        size: p.size,
        links: p.links,
        offsets: p.offsets,
    };
    crate::search::finish(job, &plant.net.factory, trial, cells, draft, true)
}

pub(crate) fn synthesize(job: &Job, plan: &Plan, trial: usize) -> Answer<Candidate> {
    let net = Network::new(plan)?;
    let mut local = job.clone();
    local.raw = Some(net.factory.inputs_s.keys().cloned().collect());
    local.recycle_overflow = false;
    if !local.design.contains_key("choices") {
        let choices = crate::synthesis::paired_rows(&local, &net.factory, trial)?;
        local.design.insert("choices".into(), Value::Array(choices));
    }
    let mut plant = Plant::new(job, net, trial)?;
    let mut result = assemble(&local, &mut plant, trial)?;
    let b = &result.b;
    let metrics = report::estimate(b, job, plan, &Value::Null);
    for p in plan.processes.iter().filter(|p| p.machine == "recycler") {
        let machines = b.entities.iter().filter(|e| e.recipe == p.recipe).count();
        let capacity = if p.recipe == plant.net.root.recipe {
            plant.net.machine_rate(plant.beacons) * machines as f64 / 2.
        } else {
            p.capacity(0) * machines as f64
        };
        result.loads.as_array_mut().ok_or("缺少回收机的负载记录")?.push(json!({"recipe":p.recipe,"machines":machines,"capacity_s":capacity,"runs_s":p.runs_s,"fraction":p.runs_s/capacity}));
    }
    result.metrics = metrics;
    result.replay = Value::Null;
    Ok(result)
}
