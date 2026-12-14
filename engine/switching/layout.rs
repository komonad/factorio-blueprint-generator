//! Construct a shared fluid-fed machine with two independent product buffers.

use super::{
    control::{self, Stock},
    Part,
};
use crate::board::*;
use crate::catalog::data;
use crate::cell::{Cell, Service};
use crate::geometry::fluid_sockets;
use crate::plan::{Answer, Process, EPS};
use serde_json::json;

fn shared(board: &mut Board, parts: &[Part<'_>; 2], center: P) -> Answer<usize> {
    let op = parts[0].process;
    let id = board.machine(op, center, E)?;
    board.entities[id].attrs["control_behavior"] = json!({"set_recipe":true});
    board.tag(center, parts[1].item);
    for socket in fluid_sockets(&op.machine, &op.recipe, E)? {
        let pipe = center + P(socket.dx, socket.dy);
        board.openings.insert(pipe, socket.fluid.clone());
        board
            .faces
            .push((pipe, socket.direction, socket.fluid.clone()));
        if socket.primary {
            board.pipe(pipe, &socket.fluid)?;
        }
    }
    Ok(id)
}

fn filtered(
    b: &mut Board,
    arm: &str,
    p: P,
    pickup: u8,
    item: &str,
    limit: Option<usize>,
) -> Answer<()> {
    let mut attrs = json!({"use_filters":true,"filter_mode":"whitelist",
        "filters":[{"index":1,"name":item,"quality":"normal","comparator":"="}]});
    if let Some(n) = limit {
        attrs["override_stack_size"] = json!(n);
    }
    b.add(arm, p, pickup, attrs)?;
    b.tag(p, item);
    Ok(())
}

fn services(parts: &[Part<'_>; 2], center: P, factor: f64) -> Vec<Service> {
    parts
        .iter()
        .map(|p| Service {
            step: p.step,
            required: p.crafts() * factor,
            centers: vec![center],
        })
        .collect()
}

fn cell(
    mut board: Board,
    inputs: Vec<Flow>,
    outputs: Vec<Flow>,
    services: Vec<Service>,
) -> Answer<Cell> {
    for p in inputs
        .iter()
        .map(|v| v.pin.before())
        .chain(outputs.iter().map(|v| v.pin.next()))
    {
        if board.occ.contains_key(&p) || !board.reserved.insert(p) {
            return Err("切换设备的物流接口冲突".into());
        }
    }
    let (origin, end) = board.bounds();
    Ok(Cell {
        board,
        inputs,
        outputs,
        origin,
        size: end - origin,
        step: services[0].step,
        count: services[0].centers.len(),
        required: services[0].required,
        services,
    })
}

fn discharge(item: &str, rate: f64) -> (usize, f64) {
    crate::inserters::discharge(rate, data().stack(item))
}

pub(super) fn independent(parts: [Part<'_>; 2]) -> Answer<Cell> {
    let total = parts.iter().map(|p| p.rate).sum::<f64>();
    let duty = parts.iter().map(|p| p.duty(2)).sum::<f64>();
    if total > 46. + EPS || duty > 0.48 + EPS {
        return Err("双端口缓存充填负荷过高".into());
    }
    let center = P(0, 0);
    let mut board = Board::default();
    let machine = shared(&mut board, &parts, center)?;
    let radius = board.entities[machine].size.0 / 2;
    let mut outputs = Vec::new();
    let mut bins = Vec::new();
    let mut served = services(&parts, center, 2.);
    let mut levels = [Stock::new(0., 8., 32); 2];
    for (i, part) in parts.iter().enumerate() {
        let d = if i == 0 { N } else { S };
        let chest = center.step(d, radius + 2);
        let pickup = (d + 2) % 4;
        let item = part.item;
        let (batch, peak) = discharge(item, part.rate);
        served[i].required = served[i].required.max(peak * 1.3 / part.yield_each());
        levels[i] = Stock::new(part.rate.max(peak), 8., 32);
        filtered(&mut board, BULK, chest.step(d, -1), pickup, item, None)?;
        bins.push(board.add("steel-chest", chest, N, json!({}))?);
        board.tag(chest, item);
        filtered(
            &mut board,
            STACK,
            chest.step(d, 1),
            pickup,
            item,
            Some(batch),
        )?;
        let belt = chest.step(d, 2);
        board.belt(belt, E)?;
        board.tag(belt, item);
        outputs.push(Flow::new(item, part.rate, belt, E));
    }
    control::install(
        &mut board,
        machine,
        &parts,
        &bins,
        [P(2, -radius - 2), P(2, radius + 2)],
        levels,
    )?;
    cell(board, vec![], outputs, served)
}

/// Install a switched producer to the west of an existing consumer. The
/// consumer and its independently routed outputs retain their original pins.
pub(crate) fn buffer_pair(
    board: &mut Board,
    plan: &crate::plan::Plan,
    center: P,
    rates: [(usize, f64); 2],
    burst: f64,
) -> Option<(Vec<Service>, serde_json::Value)> {
    let mut parts = [
        Part::new(plan, rates[0].0, rates[0].1)?,
        Part::new(plan, rates[1].0, rates[1].1)?,
    ];
    if !super::compatible(parts[0], parts[1]) || !burst.is_finite() || burst < 1. {
        return None;
    }
    parts.sort_by(|a, b| b.work().total_cmp(&a.work()).then(a.item.cmp(b.item)));
    let served = buffers(board, parts, center, burst).ok()?;
    let stock = Stock::new(parts[0].rate.max(parts[1].rate) * burst, 4., 128);
    let bins = board
        .entities
        .iter()
        .filter(|e| e.name == "steel-chest")
        .map(|e| [e.pos.0, e.pos.1])
        .collect::<Vec<_>>();
    Some((
        served,
        json!({
            "recipes":parts.map(|p|&p.process.recipe),"items":parts.map(|p|p.item),"rates":parts.map(|p|p.rate),
            "stock":[stock.low,stock.high],"bins":bins,"consumer":board.get(center)?.center(),
            "nominal_at_four":parts.iter().map(|p|p.duty(4)).sum::<f64>()
        }),
    ))
}

fn buffers(board: &mut Board, parts: [Part<'_>; 2], center: P, burst: f64) -> Answer<Vec<Service>> {
    let high = parts[0].rate.max(parts[1].rate);
    let low = parts[0].rate.min(parts[1].rate);
    let duty = parts.iter().map(|p| p.duty(4)).sum::<f64>();
    if high > 62. + EPS || high > 2. * low + EPS || duty > 0.58 + EPS {
        return Err("直供缓存充填负荷过高".into());
    }
    let db = data();
    let radius = board.get(center).ok_or("切换生产单元缺少消费机器")?.size.0 / 2;
    let r = db.machines[&parts[0].process.machine].size / 2;
    let supplier = center + P(-radius - r - 4, 0);
    let machine = shared(board, &parts, supplier)?;
    // The measured discharge capacity can exceed demand at an open sink.
    // Dimension the supply path for this actual burst as well.
    let extra = burst * (parts[0].rate + parts[1].rate)
        > 92. * crate::inserters::throughput(STACK, "direct") / 120. + EPS;
    let mut bins = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        let chest = center + P(-radius - 2, if i == 0 { -1 } else { 1 });
        filtered(board, STACK, chest.step(W, 1), W, part.item, None)?;
        bins.push(board.add("steel-chest", chest, N, json!({}))?);
        board.tag(chest, part.item);
        filtered(board, BULK, chest.step(E, 1), W, part.item, None)?;
    }
    if extra {
        let chest = center + P(-radius - 2, 0);
        board.add(BULK, chest.step(W, 1), W, json!({}))?;
        bins.push(board.add("steel-chest", chest, N, json!({}))?);
        board.add(BULK, chest.step(E, 1), W, json!({}))?;
        for part in &parts {
            for n in -1..=1 {
                board.tag(chest.step(E, n), part.item);
            }
        }
    }
    let positions = [supplier + P(-1, r + 1), supplier + P(1, r + 1)];
    control::install(
        board,
        machine,
        &parts,
        &bins,
        positions,
        [Stock::new(high * burst, 4., 128); 2],
    )?;
    let minimum = if extra { 3 } else { 2 };
    let utilization = parts.iter().map(|p| p.duty(minimum)).sum::<f64>();
    Ok(services(
        &parts,
        supplier,
        (0.96 / utilization).max(1.55).max(1.3 * burst),
    ))
}

/// A consumer-facing edge holds two filtered paths with an optional third
/// shared transfer. Its other ingredients approach from the north.
pub(super) fn adjacent(
    parts: [Part<'_>; 2],
    target: &Process,
    target_step: usize,
    runs: f64,
    required: f64,
    external: bool,
) -> Answer<Cell> {
    let db = data();
    let mut board = Board::default();
    let center = P(0, 0);
    let target_id = board.machine(target, center, N)?;
    let radius = board.entities[target_id].size.0 / 2;
    let side = radius * 2 + 1;
    let (item, qty) = target.solid_output().ok_or("直供缓存缺少成品接口")?;
    let rate = runs * qty;
    let cap = crate::inserters::drop_limit(db.stack(item));
    let hands = (rate * 1.1 / cap).ceil() as i32;
    if hands > side {
        return Err("成品端面不足".into());
    }
    // Several drop points compete for the same belt vacancies. A short
    // stack limit can lock them into a pattern that skips every tenth slot.
    let (batch, peak) = if hands == 1 && external {
        discharge(item, required * qty)
    } else {
        (16, (80. * hands as f64).min(db.belt_rate(item) / 2.))
    };
    let peak_runs = runs.max((peak / qty).min(target.capacity(7)));
    let burst = peak_runs / runs;
    let support = buffers(&mut board, parts, center, burst)?;
    let mut inputs = Vec::new();
    for (item, qty) in &target.inputs {
        if parts.iter().any(|p| p.item == item) {
            continue;
        }
        let rate = runs * qty;
        let cap = crate::inserters::pickup_limit(db.stack(item));
        let hands = (peak_runs * qty * 1.1 / cap).ceil() as i32;
        if hands > side || !inputs.is_empty() {
            return Err("额外进料端面不足".into());
        }
        let start = P(-hands / 2, -radius - 2);
        for x in 0..hands {
            let belt = start.step(E, x);
            board.belt(belt, E)?;
            board.tag(belt, item);
            board.add(BULK, belt.step(S, 1), N, json!({}))?;
            board.tag(belt.step(S, 1), item);
        }
        board.reserved.insert(start.step(E, hands));
        inputs.push(Flow::new(item, rate, start, E));
    }
    let start = P(-hands / 2, radius + 2);
    for x in 0..hands {
        let belt = start.step(E, x);
        let attrs = if external && batch < 16 {
            json!({"override_stack_size":batch})
        } else {
            json!({})
        };
        board.add(STACK, belt.step(N, 1), N, attrs)?;
        board.tag(belt.step(N, 1), item);
        board.belt(belt, E)?;
        board.tag(belt, item);
    }
    let output = Flow::new(item, rate, start.step(E, hands - 1), E);
    let mut needs = vec![Service {
        step: target_step,
        required,
        centers: vec![center],
    }];
    needs.extend(support);
    cell(board, inputs, vec![output], needs)
}
