//! A four-tile intermediate plant serves two customers on opposite sides.
use super::clusters::{belt, direct, discharge, pickup, single, solid_inputs, unit};
use super::{needs, Block};
use crate::board::*;
use crate::catalog::data;
use crate::plan::Plan;
use serde_json::json;

pub(super) fn combine(plan: &Plan, item: &str, rates: &[f64], trial: usize) -> Option<Block> {
    let &[a, b] = rates else { return None };
    let output = single(plan, item, 4)?;
    let r = &plan.processes[output];
    let mut inputs = solid_inputs(r).collect::<Vec<_>>();
    inputs.sort_by(|a, b| r.inputs[*b].total_cmp(&r.inputs[*a]));
    let &[base, tap] = inputs.as_slice() else {
        return None;
    };
    let core = single(plan, base, 4)?;
    let bridge = &plan.processes[core];
    if bridge.inputs.len() != 2 {
        return None;
    }
    let mut leaves = solid_inputs(bridge).collect::<Vec<_>>();
    if leaves.len() != 2 {
        return None;
    }
    leaves.sort_by(|a, b| bridge.inputs[*a].total_cmp(&bridge.inputs[*b]));
    if trial % 2 == 1 {
        leaves.reverse();
    }
    let mut block = Block::new("island", output);
    let supply = needs(plan, output, item, a + b) * r.inputs[base];
    let shared = needs(plan, core, base, supply);
    unit(&mut block, plan, core, P(0, 0), N, shared)?;
    for (&k, (y, hand, d)) in leaves.iter().zip([(-6, -3, S), (5, 2, N)]) {
        let step = single(plan, k, 5)?;
        let op = &plan.processes[step];
        if op.inputs.is_empty() || solid_inputs(op).next().is_some() {
            return None;
        }
        let rate = shared * bridge.inputs[k];
        unit(
            &mut block,
            plan,
            step,
            P(0, y),
            d,
            needs(plan, step, k, rate),
        )?;
        let row = [0, -1, 1, -2].map(|x| P(x, hand));
        direct(&mut block.cell.board, &row, d, k, rate)?;
    }
    for (&q, (x, hand, edge, d, facing)) in rates.iter().zip([(-5, -3, -7, W, N), (5, 2, 6, E, S)])
    {
        let work = needs(plan, output, item, q);
        let transfer = work * r.inputs[base];
        let extra = work * r.inputs[tap];
        if transfer <= data().belt_rate(base) / 2. || q > 70. || extra > 74. {
            return None;
        }
        unit(&mut block, plan, output, P(x, 0), facing, work)?;
        let b = &mut block.cell.board;
        let points = [1, 0, -1, -2].map(|y| P(hand, y));
        direct(b, &points, d, base, transfer)?;
        pickup(b, P(edge, -3), S, tap, extra)?;
        discharge(b, P(edge, 2), S, item, q)?;
        let pickup = P(edge, -4);
        let inward = (d + 2) % 4;
        belt(b, pickup, inward, tap)?;
        b.reserved.insert(pickup.step(inward, 1));
        let drop = P(edge, 3);
        belt(b, drop, E, item)?;
        block.inlet(tap, extra, Pin::new(pickup, inward), false);
        block.outlet(item, q, Pin::new(drop, E));
    }
    block.details = json!({"item":item,"count":2,"rate":a+b,"chain":[base,leaves[0],leaves[1]]});
    block.finish().ok()
}
