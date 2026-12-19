//! Match exposed belt faces before placing external terminals. Row coordinates
//! follow inserter contacts, so only compatible lanes can occupy the same tiles.

use crate::board::*;
use crate::catalog::{data, Rates};
use crate::cell::Cell;
use crate::floor::Draft;
use crate::plan::{Answer, Job, Plan, EPS};
use crate::report::Candidate;
use serde_json::json;

pub(crate) mod contacts;
mod inlet;

#[derive(Clone)]
struct Face {
    feed: Rates,
    pickups: (i32, i32),
    drops: (i32, i32),
    product: String,
    rate: f64,
    height: i32,
}

impl Face {
    fn read(c: &Cell) -> Option<Self> {
        let [output] = c.outputs.as_slice() else {
            return None;
        };
        let feed = c
            .inputs
            .iter()
            .map(|f| (f.name.clone(), f.rate))
            .collect::<Rates>();
        let source = c.inputs.first()?.pin.p;
        let dest = output.pin.p;
        if feed.len() != c.inputs.len()
            || feed.len() > 2
            || c.inputs
                .iter()
                .any(|f| f.pin.p != source || data().is_fluid(&f.name))
            || output.pin.d != E
            || data().is_fluid(&output.name)
            || !c.services.is_empty()
            || !c.board.wires.is_empty()
            || !c.board.tunnels.is_empty()
            || !c.board.pipes.is_empty()
            || !c.board.tails.is_empty()
            || !c.board.hands.is_empty()
            || source.1 != c.origin.1
            || dest.1 != source.1 + c.size.1 - 1
        {
            return None;
        }
        let mut pickups = (i32::MAX, i32::MIN);
        let mut drops = pickups;
        for e in &c.board.entities {
            if e.name == TURBO && e.d == E && [source.1, dest.1].contains(&e.pos.1) {
                continue;
            }
            if !e.recipe.is_empty() && e.name != "recycler" {
                continue;
            }
            if !e.name.ends_with("inserter") || e.d != N || e.name == crate::inserters::LONG {
                return None;
            }
            let a = e.pos.step(e.d, 1);
            let z = e.pos.step(e.d, -1);
            let contact = if a.1 == source.1 && !c.board.get(z)?.recipe.is_empty() {
                &mut pickups
            } else if z.1 == dest.1 && !c.board.get(a)?.recipe.is_empty() {
                &mut drops
            } else {
                return None;
            };
            contact.0 = contact.0.min(e.pos.0);
            contact.1 = contact.1.max(e.pos.0);
        }
        if pickups.0 > pickups.1 || drops.0 > drops.1 {
            return None;
        }
        Some(Self {
            feed,
            pickups,
            drops,
            product: output.name.clone(),
            rate: output.rate,
            height: c.size.1,
        })
    }
}

fn link(b: &mut Board, from: P, x: i32, cargo: &Rates) -> Answer<()> {
    for i in from.0..=x {
        let p = P(i, from.1);
        b.belt(p, E)?;
        for k in cargo.keys() {
            b.tag(p, k);
        }
    }
    Ok(())
}

struct Row {
    cell: Cell,
    face: Face,
    input: i32,
    output: i32,
}

impl Row {
    fn place(c: &Cell, f: &Face, top: i32, reflected: bool) -> Answer<Self> {
        let mut cell = c.clone();
        let mut board = Board::default();
        let input = if reflected { top + f.height - 1 } else { top };
        let output = if reflected { top } else { top + f.height - 1 };
        for e in &c.board.entities {
            if e.name == TURBO {
                continue;
            }
            let mut body = e.clone();
            let y = e.pos.1 - c.origin.1;
            body.pos.1 = if reflected {
                top + f.height - y - e.size.1 % 2
            } else {
                top + y
            };
            if reflected && e.name.ends_with("inserter") {
                body.d = S;
            }
            board.insert(body)?;
        }
        cell.board = board;
        Ok(Self {
            cell,
            face: f.clone(),
            input,
            output,
        })
    }
}

fn mount(plan: &Plan, rows: &[Row], h: i32, variant: usize) -> Answer<Draft> {
    let mut b = Board::default();
    let mut feeds = std::collections::BTreeMap::<i32, Rates>::new();
    let mut outputs = std::collections::BTreeMap::<i32, Rates>::new();
    for row in rows {
        for (k, q) in &row.face.feed {
            *feeds
                .entry(row.input)
                .or_default()
                .entry(k.clone())
                .or_default() += q;
        }
        *outputs
            .entry(row.output)
            .or_default()
            .entry(row.face.product.clone())
            .or_default() += row.face.rate;
    }
    let left = inlet::connect(&mut b, &feeds, h, variant)?;
    let min = rows
        .iter()
        .map(|r| r.cell.board.bounds().0 .0)
        .min()
        .unwrap();
    let max = rows
        .iter()
        .map(|r| r.cell.board.bounds().1 .0)
        .max()
        .unwrap();
    let offset = P(left + 1 - min, 0);
    for r in rows {
        b.append(&r.cell.board, offset)?;
    }
    for (&y, items) in &feeds {
        let last = rows
            .iter()
            .filter(|r| r.input == y)
            .map(|r| r.face.pickups.1)
            .max()
            .unwrap();
        link(&mut b, P(left + 1, y), offset.0 + last, items)?;
    }
    let mut right = offset.0 + max - 1;
    // A collector crossing the end of a feed needs an insulating gap.
    if outputs.len() > 1 && feeds.keys().any(|&y| b.get(P(right, y)).is_some()) {
        right += 1;
    }
    let mut outlets = Vec::new();
    for (&y, items) in &outputs {
        let first = rows
            .iter()
            .filter(|r| r.output == y)
            .map(|r| r.face.drops.0)
            .min()
            .unwrap();
        link(&mut b, P(offset.0 + first, y), right, items)?;
        outlets.push(y);
    }
    let item = &rows[0].face.product;
    let port = match *outlets.as_slice() {
        [y] => P(right + 1, y),
        [a, z] if z - a >= 2 => {
            let x = right + 1;
            let mid = (a + z) / 2;
            for y in a..=z {
                let p = P(x, y);
                b.belt(
                    p,
                    if y < mid {
                        S
                    } else if y > mid {
                        N
                    } else {
                        E
                    },
                )?;
                b.tag(p, item);
            }
            P(x + 1, mid)
        }
        _ => return Err("出料带无法共用同一出口".into()),
    };
    b.port(port, item, true)?;
    let size = P(port.0 + 1, h);
    crate::fabric::check_grid(size)?;
    for (p, k, out) in b.ports.clone() {
        if !out {
            let id = b.occ[&p];
            crate::cell::limit_inventory(&mut b, id, &k, plan.inputs_s[&k], &[]);
            if !crate::inserters::allowed(STACK)
                && plan.inputs_s[&k] <= plan.belts.input.speed(data()) + EPS
            {
                b.entities[id].attrs["belt_stack_size_override"] = json!(1);
            }
        }
    }
    Ok(Draft {
        b,
        size,
        links: Vec::new(),
        offsets: vec![offset; rows.len()],
    })
}

fn matching(rows: &[Face], plan: &Plan, share_output: bool) -> bool {
    if plan.outputs_s.len() != 1 || plan.inputs_s.is_empty() || plan.inputs_s.len() > 2 {
        return false;
    }
    let item = &rows[0].product;
    let mut feed = Rates::new();
    let mut total = 0.;
    for f in rows {
        if &f.product != item
            || f.rate > data().belt_rate(item) / 2. + EPS
            || f.feed.keys().ne(rows[0].feed.keys())
        {
            return false;
        }
        for (k, q) in &f.feed {
            *feed.entry(k.clone()).or_default() += q;
        }
        total += f.rate;
    }
    if total > data().belt_rate(item) + EPS
        || !plan
            .outputs_s
            .get(item)
            .is_some_and(|q| (q - total).abs() <= EPS)
        || feed.keys().ne(plan.inputs_s.keys())
    {
        return false;
    }
    feed.iter().all(|(k, q)| {
        let single = plan.belts.input.speed(data());
        let cap = if !crate::inserters::allowed(STACK) && *q <= single + EPS {
            single
        } else {
            data().belt_rate(k)
        };
        (q - plan.inputs_s[k]).abs() <= EPS
            && *q <= cap + EPS
            && (feed.len() == 1
                || if share_output {
                    rows.iter().all(|r| r.feed[k] <= cap / 2. + EPS)
                } else {
                    *q <= cap / 2. + EPS
                })
    })
}

pub(crate) fn eligible(job: &Job, plan: &Plan) -> bool {
    let [op] = plan.processes.as_slice() else {
        return false;
    };
    !op.beacons
        && !data().heating.contains(&plan.surface)
        && !job.recycle_overflow
        && op.solid_output().is_some()
        && op.inputs.len() <= 2
        && op.inputs.keys().all(|k| !data().is_fluid(k))
        && !job.floor.contains_key("row_counts")
        && job.design.get("shared").is_none_or(|v| v != true)
        && job.allocation.is_empty()
}

// At exact saturation there is no time to recover from a missed pickup.
// Shorten a balanced group toward the smallest row with positive slack,
// preserving paired hands on two-tile work faces.
fn lower_bound(plan: &Plan, rows: usize) -> Option<(usize, usize)> {
    let [op] = plan.processes.as_slice() else {
        return None;
    };
    let nominal = op.runs_s / op.capacity(0) / rows as f64;
    let stride = if data().machines[&op.machine].size == 2 {
        2
    } else {
        1
    };
    let limit = ((nominal + EPS).floor() as usize + 1).next_multiple_of(stride);
    Some((limit, stride))
}

pub(crate) fn next_counts(plan: &Plan, counts: &[usize]) -> Option<Vec<usize>> {
    let &current = counts.first()?;
    if counts.iter().any(|&n| n != current) {
        return None;
    }
    let (limit, stride) = lower_bound(plan, counts.len() * groups(plan))?;
    if current <= limit {
        return None;
    }
    let next = (current + limit) / 2 / stride * stride;
    Some(vec![next; counts.len()])
}

fn groups(plan: &Plan) -> usize {
    [
        (plan.belts.input, &plan.inputs_s),
        (plan.belts.output, &plan.outputs_s),
    ]
    .into_iter()
    .flat_map(|(side, flows)| {
        flows
            .iter()
            .filter(|(k, _)| !data().is_fluid(k))
            .map(move |(k, q)| (q / side.rate(data(), k) - EPS).ceil() as usize)
    })
    .max()
    .unwrap_or(1)
    .max(1)
}

/// A panel has a complete discharge and one tap per input. Recompute supply
/// on the combined demand so low-rate ingredients can share a single inlet.
fn tile(plan: &Plan, panel: &Plan, mut unit: Draft, n: usize, trial: usize) -> Answer<Draft> {
    if n == 1 {
        return Ok(unit);
    }
    let taps = unit
        .b
        .ports
        .iter()
        .filter(|(_, _, out)| !*out)
        .map(|(p, k, _)| (*p, k.clone()))
        .collect::<Vec<_>>();
    unit.b.ports.retain(|(_, _, out)| *out);
    unit.b
        .remove_unwired(&taps.iter().map(|(p, _)| *p).collect());
    let mut bus = crate::flow::Bus::default();
    let mut b = Board::default();
    let mut offsets = Vec::new();
    let clearance = 2 + ((trial + n.saturating_sub(2) * 3) % (2 * n + 1)) as i32;
    let size = P(unit.size.0 + clearance, unit.size.1 * n as i32);
    crate::fabric::check_grid(size)?;
    for index in 0..n {
        let offset = P(clearance, unit.size.1 * index as i32);
        b.append(&unit.b, offset)?;
        offsets.extend(unit.offsets.iter().map(|&p| p + offset));
        for (p, k) in &taps {
            let pin = p.step(E, 1);
            bus.add(Flow::new(k, panel.inputs_s[k], pin, E), offset, false);
        }
    }
    crate::floor::banks(plan, &mut b, size, &mut bus, false, false)?;
    let links = crate::flow::connect(bus, &mut b, size)?;
    Ok(Draft {
        b,
        size,
        links,
        offsets,
    })
}

pub(crate) fn explore(job: &Job, plan: &Plan, cells: &[Cell], trial: usize) -> Option<Candidate> {
    if plan.processes.len() != 1
        || data().heating.contains(&plan.surface)
        || !plan.recycle_s.is_empty()
        || job.recycle_overflow
        || plan.outputs_s.len() != 1
        || plan.inputs_s.len() > 2
        || plan.inputs_s.keys().any(|k| data().is_fluid(k))
    {
        return None;
    }
    let n = groups(plan);
    if n > 128 {
        return None;
    }
    let single = explore_groups(job, plan, cells, trial, n);
    // A single belt group leaves one long row when the depth cap asks for a
    // squarer factory. Try a two-tile split first (the depth-40 shape), then
    // two full-rate half rows and a three-tile split; return the first
    // candidate that passes every constraint.
    if n == 1
        && job.max_depth.is_some()
        && single.as_ref().is_none_or(|c| c.check(job, plan).is_err())
    {
        let mut best = single;
        if let Some(winner) = prefer(
            job,
            plan,
            &mut best,
            explore_groups(job, plan, cells, trial, 2),
        ) {
            return Some(winner);
        }
        if let Some(winner) = prefer(job, plan, &mut best, explore_rows(job, plan, trial)) {
            return Some(winner);
        }
        if let Some(winner) = prefer(
            job,
            plan,
            &mut best,
            explore_groups(job, plan, cells, trial, 3),
        ) {
            return Some(winner);
        }
        return best;
    }
    single
}

/// Keep the smallest failing split while returning the first candidate that
/// satisfies every constraint.
fn prefer(
    job: &Job,
    plan: &Plan,
    best: &mut Option<Candidate>,
    candidate: Option<Candidate>,
) -> Option<Candidate> {
    let candidate = candidate?;
    if candidate.check(job, plan).is_ok() {
        return Some(candidate);
    }
    *best = Some(match best.take() {
        Some(other) => crate::search::choose(job, plan, Ok(other), Ok(candidate)).ok()?,
        None => candidate,
    });
    None
}

fn explore_groups(
    job: &Job,
    plan: &Plan,
    cells: &[Cell],
    trial: usize,
    n: usize,
) -> Option<Candidate> {
    let scaled;
    let panel = if n == 1 {
        plan
    } else {
        scaled = crate::placement::regions::divide(plan, n as i32);
        &scaled
    };
    let cells = if n == 1 {
        cells.to_vec()
    } else {
        crate::cell::build(job, panel, trial).ok()?
    };
    explore_shape(job, plan, panel, cells, trial, n)
}

/// Two full-rate rows of half size: build one half-rate panel cell, then put
/// two copies through the ordinary multi-row mount. Keeps the machine count
/// exact when a three-way division would round it up.
fn explore_rows(job: &Job, plan: &Plan, trial: usize) -> Option<Candidate> {
    let panel = crate::placement::regions::divide(plan, 2);
    let mut cells = crate::cell::build(job, &panel, trial).ok()?;
    if cells.len() != 1 {
        return None;
    }
    let row = cells.pop()?;
    explore_shape(job, plan, plan, vec![row.clone(), row], trial, 1)
}

fn explore_shape(
    job: &Job,
    plan: &Plan,
    panel: &Plan,
    mut cells: Vec<Cell>,
    trial: usize,
    n: usize,
) -> Option<Candidate> {
    if cells.is_empty() || cells.len() > 2 {
        return None;
    }
    let targets = job.floor.get("row_counts").and_then(|v| v.as_array());
    if targets.is_some_and(|v| v.len() != cells.len()) {
        return None;
    }
    let (limit, stride) = lower_bound(panel, cells.len())?;
    for (i, cell) in cells.iter_mut().enumerate() {
        Face::read(cell)?;
        let mut count = targets
            .and_then(|v| v[i].as_u64())
            .map_or(cell.count, |v| v as usize);
        if targets.is_none()
            && eligible(job, plan)
            && stride == 2
            && !count.is_multiple_of(2)
            && count > limit
        {
            count -= 1;
        }
        if count != cell.count {
            *cell = crate::cell::resize(panel, cell, count).ok()?;
        }
        crate::inserters::before_power(&mut cell.board);
    }
    let faces = cells.iter().map(Face::read).collect::<Option<Vec<_>>>()?;
    let mut best = None;
    for &outer in if cells.len() == 1 {
        &[true][..]
    } else {
        &[true, false][..]
    } {
        if !matching(&faces, panel, outer) {
            continue;
        }
        let mut top = 0;
        let mut rows = Vec::new();
        for (i, (cell, face)) in cells.iter().zip(&faces).enumerate() {
            rows.push(Row::place(cell, face, top, (i == 1) == outer).ok()?);
            top += face.height - 1;
        }
        let h = top + 1;
        let candidate = mount(panel, &rows, h, trial)
            .and_then(|d| tile(plan, panel, d, n, trial))
            .and_then(|d| {
                crate::search::finish(
                    job,
                    plan,
                    trial,
                    (0..n)
                        .flat_map(|_| rows.iter().map(|r| r.cell.clone()))
                        .collect(),
                    d,
                    false,
                )
            });
        if let Ok(mut c) = candidate {
            let mut resolved = job.clone();
            resolved.floor.insert(
                "row_counts".into(),
                json!(cells.iter().map(|r| r.count).collect::<Vec<_>>()),
            );
            c.replay = crate::search::replay_settings(&resolved, plan, trial, false).ok()?;
            best = Some(if let Some(other) = best {
                crate::search::choose(job, plan, Ok(other), Ok(c)).ok()?
            } else {
                c
            });
        }
    }
    best
}
