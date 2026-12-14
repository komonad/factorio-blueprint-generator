//! Share lightly loaded machines across two solid products of one fluid.
//! Selection is based on installed equipment, material demand and free edges.

use crate::board::E;
use crate::catalog::{data, Map};
use crate::cell::Cell;
use crate::geometry::fluid_sockets;
use crate::plan::{Answer, Job, Plan, Process, EPS};
use std::collections::BTreeSet;

mod control;
mod layout;
pub(crate) use control::guards;
pub(crate) use layout::buffer_pair;

#[derive(Clone, Copy)]
struct Part<'a> {
    process: &'a Process,
    step: usize,
    item: &'a str,
    rate: f64,
}

impl<'a> Part<'a> {
    fn new(plan: &'a Plan, step: usize, rate: f64) -> Option<Self> {
        let process = &plan.processes[step];
        let (item, _) = process.solid_output()?;
        let db = data();
        let machine = &db.machines[&process.machine];
        let (fluid, _) = process.inputs.first_key_value()?;
        if !(rate > EPS && rate.is_finite())
            || process.inputs.len() != 1
            || !db.is_fluid(fluid)
            || process.outputs.len() != 1
            || db.spoil_ticks.contains_key(item)
            || !matches!(machine.size, 3 | 5)
            || machine.burner.is_some()
            || process.machine == "electric-furnace"
            || db.stack(item) < 16
        {
            return None;
        }
        Some(Self {
            process,
            step,
            item,
            rate,
        })
    }
    fn yield_each(&self) -> f64 {
        self.process.outputs[self.item]
    }
    fn crafts(&self) -> f64 {
        self.rate / self.yield_each()
    }
    fn duty(&self, towers: usize) -> f64 {
        self.crafts() / self.process.capacity(towers)
    }
    fn work(&self) -> f64 {
        data().recipes[&self.process.recipe].time / self.yield_each()
    }
}

fn compatible(a: Part<'_>, b: Part<'_>) -> bool {
    let p = a.process;
    let q = b.process;
    if a.item == b.item
        || p.machine != q.machine
        || p.prod != q.prod
        || p.speed != q.speed
        || !p.inputs.keys().eq(q.inputs.keys())
    {
        return false;
    }
    let ports = |op: &Process| {
        fluid_sockets(&op.machine, &op.recipe, E).ok().map(|v| {
            v.into_iter()
                .map(|s| (s.fluid, s.dx, s.dy, s.primary, s.direction, s.inlet))
                .collect::<Vec<_>>()
        })
    };
    matches!((ports(p),ports(q)),(Some(x),Some(y)) if x==y && x.iter().any(|s|s.3&&s.5))
}

fn ordinary_source(c: &Cell) -> bool {
    c.services.is_empty() && c.inputs.is_empty() && c.outputs.len() == 1 && c.board.wires.is_empty()
}

// A composite can already own part of the upstream capacity. Only unbound
// output flows may be debited. Raw supply stays on the external input bus.
fn candidates(plan: &Plan, cells: &[Cell]) -> (Map<usize>, Vec<f64>) {
    let mut sources = Map::new();
    let mut ambiguous = BTreeSet::new();
    let mut available = vec![0.; plan.processes.len()];
    for cell in cells.iter().filter(|c| ordinary_source(c)) {
        let flow = &cell.outputs[0];
        let Some(part) = Part::new(plan, cell.step, flow.rate) else {
            continue;
        };
        if flow.name != part.item {
            continue;
        }
        available[cell.step] += flow.rate;
        if sources
            .insert(flow.name.clone(), cell.step)
            .is_some_and(|i| i != cell.step)
        {
            ambiguous.insert(flow.name.as_str());
        }
    }
    sources.retain(|item, _| !ambiguous.contains(item.as_str()));
    (sources, available)
}

struct Replacement {
    units: Vec<Cell>,
    draw: [(usize, f64); 2],
}

fn direct(
    plan: &Plan,
    cell: &Cell,
    eligible: &Map<usize>,
    available: &[f64],
    requested: bool,
) -> Option<Replacement> {
    let op = &plan.processes[cell.step];
    if !cell.services.is_empty()
        || !cell.board.wires.is_empty()
        || cell.outputs.len() != 1
        || !(2..=3).contains(&cell.inputs.len())
        || op.outputs.len() != 1
        || op.inputs.len() != cell.inputs.len()
        || !matches!(data().machines[&op.machine].size, 3 | 5)
        || op.inputs.keys().any(|k| data().is_fluid(k))
    {
        return None;
    }
    let (output, yield_each) = op.solid_output()?;
    let runs = cell.outputs[0].rate / yield_each;
    let external = plan.outputs_s.contains_key(output);
    let mut feasible = Vec::new();
    for (i, first) in cell.inputs.iter().enumerate() {
        for other in &cell.inputs[i + 1..] {
            let (Some(&a), Some(&b)) = (eligible.get(&first.name), eligible.get(&other.name))
            else {
                continue;
            };
            if first.rate > available[a] + EPS || other.rate > available[b] + EPS {
                continue;
            }
            let left = Part::new(plan, a, first.rate)?;
            let right = Part::new(plan, b, other.rate)?;
            if !compatible(left, right) {
                continue;
            }
            let mut pair = [left, right];
            pair.sort_by(|a, b| b.work().total_cmp(&a.work()).then(a.item.cmp(b.item)));
            let limit = if requested {
                cell.count + 1
            } else {
                cell.count
            };
            for n in 1..=limit {
                let divide = n as f64;
                let required = cell.required / divide;
                if required > op.capacity(7) + EPS {
                    continue;
                }
                let pieces = pair.map(|p| Part {
                    rate: p.rate / divide,
                    ..p
                });
                let Ok(unit) =
                    layout::adjacent(pieces, op, cell.step, runs / divide, required, external)
                else {
                    continue;
                };
                let debit = pair.map(|p| (p.step, p.rate));
                feasible.push((n, unit, debit));
                break;
            }
        }
    }
    let (n, unit, draw) = feasible
        .into_iter()
        .min_by_key(|(n, c, _)| (*n, c.size.area()))?;
    Some(Replacement {
        units: vec![unit; n],
        draw,
    })
}

fn reduce(cells: &mut [Cell], step: usize, mut amount: f64) -> Answer<()> {
    for cell in cells
        .iter_mut()
        .filter(|c| c.step == step && ordinary_source(c))
    {
        let flow = &mut cell.outputs[0];
        if flow.rate <= EPS {
            continue;
        }
        let used = amount.min(flow.rate);
        cell.required *= (flow.rate - used) / flow.rate;
        flow.rate -= used;
        amount -= used;
        if amount <= EPS {
            break;
        }
    }
    if amount > EPS {
        return Err("切换设备的可分配产量不足".into());
    }
    Ok(())
}

pub(crate) fn coalesce(job: &Job, plan: &Plan, cells: &mut Vec<Cell>, trial: usize) -> Answer<()> {
    let flag = job.constraints.get("switches").and_then(|v| v.as_bool());
    let requested = flag == Some(true);
    if flag == Some(false)
        || (!requested && trial % 4 == 3)
        || data().heating.contains(&plan.surface)
    {
        return Ok(());
    }
    let (eligible, mut available) = candidates(plan, cells);
    if eligible.len() < 2 {
        return Ok(());
    }
    let mut remove = BTreeSet::new();
    let mut fresh = Vec::new();
    for i in 0..cells.len() {
        if let Some(replacement) = direct(plan, &cells[i], &eligible, &available, requested) {
            for (step, rate) in replacement.draw {
                reduce(cells, step, rate)?;
                available[step] -= rate;
            }
            remove.insert(i);
            fresh.extend(replacement.units);
        }
    }
    let mut free = Vec::new();
    for (i, c) in cells.iter().enumerate() {
        if !ordinary_source(c) || eligible.get(&c.outputs[0].name) != Some(&c.step) {
            continue;
        }
        let q = c.outputs[0].rate;
        if q <= EPS {
            remove.insert(i);
            continue;
        }
        if q < 46. && c.count == 1 {
            if let Some(p) = Part::new(plan, c.step, q) {
                free.push((i, p));
            }
        }
    }
    free.sort_by(|a, b| a.1.rate.total_cmp(&b.1.rate).then(a.0.cmp(&b.0)));
    for &(i, a) in &free {
        if remove.contains(&i) {
            continue;
        }
        for &(j, b) in free.iter().rev() {
            if i == j || remove.contains(&j) || !compatible(a, b) {
                continue;
            }
            if let Ok(cell) = layout::independent([a, b]) {
                remove.extend([i, j]);
                fresh.push(cell);
                break;
            }
        }
    }
    if !remove.is_empty() {
        let mut rows = std::mem::take(cells)
            .into_iter()
            .enumerate()
            .filter_map(|(i, c)| (!remove.contains(&i)).then_some(c))
            .collect::<Vec<_>>();
        rows.extend(fresh);
        *cells = rows;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
