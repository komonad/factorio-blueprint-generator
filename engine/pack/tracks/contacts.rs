//! Solve contact positions on a pair of facing machines. A track needs
//! one exposed tile per distinct hand position. Two pickups may share
//! that tile, and opposite drops use different lanes.

use super::{inlet, link};
use crate::board::*;
use crate::catalog::{data, Rates};
use crate::cell::{Cell, Service};
use crate::floor::Draft;
use crate::inserters::{self, LONG};
use crate::plan::{Answer, Job, Plan, EPS};
use crate::report::Candidate;
use serde_json::json;
use std::collections::BTreeMap;

pub(crate) fn enabled(job: &Job, plan: &Plan) -> bool {
    (job.objective == "area"
        || job
            .optimize
            .iter()
            .any(|v| v == "area" || v.get("area").is_some()))
        && !job.floor.contains_key("contacts")
        && super::eligible(job, plan)
        && inserters::allowed(LONG)
}

#[derive(Clone, Copy, Debug)]
struct Contact {
    pos: P,
    d: u8,
    arm: &'static str,
}

#[derive(Clone, Copy, Debug)]
struct Section {
    height: i32,
    input: i32,
    output: i32,
    hands: [Contact; 4],
}

fn sections(s: i32) -> Vec<Section> {
    let mut options = Vec::new();
    let short = inserters::pickup();
    if !inserters::allowed(LONG) || short == STACK {
        return options;
    }
    for gap in 2..=7 {
        let height = 2 * s + gap;
        let channel = s..s + gap;
        for input in channel.clone() {
            for output in channel.clone().filter(|&y| y != input) {
                let domain = |bottom: bool, feed: bool| {
                    let (dir, machine) = if bottom {
                        (-1, height - s..height)
                    } else {
                        (1, 0..s)
                    };
                    let mut choices = Vec::new();
                    let track = if feed { input } else { output };
                    for (arm, reach) in [(short, 1), (LONG, 2)] {
                        let y = track - dir * reach;
                        if [input, output].contains(&y)
                            || !channel.contains(&y)
                            || !machine.contains(&(y - dir * reach))
                        {
                            continue;
                        }
                        for x in 0..s {
                            choices.push(Contact {
                                pos: P(x, y),
                                d: if bottom == feed { N } else { S },
                                arm,
                            });
                        }
                    }
                    choices
                };
                let top_out = domain(false, false);
                let bottom_in = domain(true, true);
                let bottom_out = domain(true, false);
                for a in domain(false, true) {
                    for &b in &top_out {
                        if a.pos == b.pos {
                            continue;
                        }
                        for &c in &bottom_in {
                            if a.pos.0 != c.pos.0 || [a.pos, b.pos].contains(&c.pos) {
                                continue;
                            }
                            for &d in &bottom_out {
                                if b.pos.0 != d.pos.0 || [a.pos, b.pos, c.pos].contains(&d.pos) {
                                    continue;
                                }
                                options.push(Section {
                                    height,
                                    input,
                                    output,
                                    hands: [a, b, c, d],
                                });
                            }
                        }
                    }
                }
            }
        }
        if !options.is_empty() {
            break;
        }
    }
    options.sort_by_key(|f| (f.hands[0].pos.0 - f.hands[1].pos.0).abs());
    options
}

fn select(
    s: i32,
    bands: usize,
    count: usize,
    combine: bool,
    trial: usize,
) -> Answer<(Vec<Section>, usize)> {
    let options = sections(s);
    let mut combinations = Vec::new();
    for a in &options {
        if bands == 1 {
            combinations.push(vec![*a]);
            continue;
        }
        for b in &options {
            // An eastbound feed reaching the last column can side-load
            // into a vertical collector. Only inward-facing feeds cross it.
            let crosses = |section: &Section| {
                let i = section.hands[0].pos.0;
                if count.is_multiple_of(2) {
                    i == 0
                } else {
                    i == s - 1
                }
            };
            if combine && (a.input > a.output && crosses(a) || b.input < b.output && crosses(b)) {
                continue;
            }
            combinations.push(vec![*a, *b]);
        }
    }
    combinations.sort_by_key(|v| v.iter().map(|sec| s - 1 - sec.hands[1].pos.0).sum::<i32>());
    let selected = combinations
        .get(trial % combinations.len().max(1))
        .ok_or("找不到相容的取放点")?;
    let phase = trial / combinations.len();
    Ok((selected.clone(), phase))
}

fn merge(
    b: &mut Board,
    x: i32,
    rows: &[i32],
    product: &str,
    combine: bool,
    variant: usize,
) -> Answer<i32> {
    let [a, z] = *rows else {
        b.port(P(x, rows[0]), product, true)?;
        return Ok(x + 1);
    };
    if !combine {
        for &y in rows {
            b.port(P(x, y), product, true)?;
        }
        return Ok(x + 1);
    }
    let mid = (a + z) / 2;
    let splitter = !variant.is_multiple_of(3);
    for y in a..=z {
        let p = P(x, y);
        let dir = if y < mid {
            S
        } else if y > mid + i32::from(splitter) {
            N
        } else {
            E
        };
        b.belt(p, dir)?;
        b.tag(p, product);
    }
    if splitter {
        let p = P(x + 1, mid + 1);
        b.add("turbo-splitter", p, E, json!({}))?;
        b.tag(p, product);
    }
    // Keep a straight tile between the last side load and the meter.
    let outlet = P(
        x + 1 + i32::from(splitter),
        mid + i32::from(variant % 3 == 2),
    );
    b.belt(outlet, E)?;
    b.tag(outlet, product);
    b.port(outlet.step(E, 1), product, true)?;
    Ok(outlet.0 + 2)
}

pub(crate) fn solve(job: &Job, plan: &Plan, trial: usize) -> Answer<Candidate> {
    // A module can expose each collector independently. A pair of slow
    // outlets need not duplicate a full-rate input and its splitter bank.
    let n = plan
        .inputs_s
        .iter()
        .filter(|(k, _)| !data().is_fluid(k))
        .map(|(k, q)| q / plan.belts.input.rate(data(), k))
        .chain(
            plan.outputs_s
                .iter()
                .filter(|(k, _)| !data().is_fluid(k))
                .map(|(_, q)| q / (2. * plan.belts.output.speed(data()))),
        )
        .map(|q| (q - EPS).ceil() as usize)
        .max()
        .unwrap_or(1)
        .max(1);
    if !(1..=128).contains(&n) {
        return Err("进出料分区数量超出范围".into());
    }
    let scaled;
    let panel = if n == 1 {
        plan
    } else {
        scaled = crate::placement::regions::divide(plan, n as i32);
        &scaled
    };
    let (cell, unit, count) = place(job, panel, trial)?;
    let draft = super::tile(plan, panel, unit, n, trial)?;
    let mut result = crate::search::finish(job, plan, trial, vec![cell; n], draft, false)?;
    let mut fixed = job.clone();
    fixed.floor.insert("contacts".into(), json!(true));
    fixed.floor.insert("row_counts".into(), json!([count]));
    result.replay = crate::search::replay_settings(&fixed, plan, trial, false)?;
    Ok(result)
}

// Each lane must sustain its own row. The faster short arm cannot use its
// spare swings to fill a machine serviced by the opposite long arm.
fn hand_load(flows: &Rates, feed: bool, limit: Option<usize>) -> f64 {
    [inserters::pickup(), LONG]
        .into_iter()
        .map(|name| {
            let batch = limit
                .unwrap_or(usize::MAX)
                .min(inserters::hand_capacity(name));
            flows
                .iter()
                .map(|(k, q)| {
                    q / inserters::belt_service(name, k, feed, batch.min(data().stack(k)))
                })
                .sum::<f64>()
        })
        .fold(0., f64::max)
}

fn place(job: &Job, plan: &Plan, trial: usize) -> Answer<(Cell, Draft, usize)> {
    let [op] = plan.processes.as_slice() else {
        return Err("接触布局需要单一工序".into());
    };
    if op.beacons
        || op.machine == "recycler"
        || op.outputs.len() != 1
        || plan.outputs_s.len() != 1
        || !plan.recycle_s.is_empty()
        || data().heating.contains(&plan.surface)
        || !(1..=2).contains(&plan.inputs_s.len())
        || plan
            .inputs_s
            .keys()
            .chain(plan.outputs_s.keys())
            .any(|k| data().is_fluid(k))
        || job.recycle_overflow
        || !job.allocation.is_empty()
        || job.design.get("shared").is_some_and(|v| v == true)
    {
        return Err("接触布局需要至多两种固体进料、单一产物和无塔设备".into());
    }
    let s = data().machines[&op.machine].size;
    if !(2..=3).contains(&s) {
        return Err("设备宽度不适合接触布局".into());
    }
    let (product, &rate) = plan.outputs_s.first_key_value().unwrap();
    let mut bands = 1;
    let mut stacks = BTreeMap::new();
    for (k, &q) in &plan.inputs_s {
        let side = plan.belts.input;
        if q > side.rate(data(), k) + EPS {
            return Err(format!("{k} 需要多个进料口"));
        }
        let layers = side.layers(data(), k);
        let need = (q * plan.inputs_s.len() as f64 / side.speed(data()) - EPS).ceil() as usize;
        bands = bands.max(need.div_ceil(layers));
        stacks.insert(k, need.max(1));
    }
    let out = plan.belts.output.speed(data());
    bands = bands.max((rate / out - EPS).ceil() as usize);
    if bands > 2 {
        return Err("接触布局需要更多并行生产带".into());
    }
    let nominal = (op.runs_s / op.capacity(0))
        .max(hand_load(&plan.inputs_s, true, None))
        .max(hand_load(&plan.outputs_s, false, None));
    let available = job
        .floor
        .get("row_counts")
        .map_or(64, |a| a[0].as_u64().unwrap()) as f64;
    if bands == 1 && (nominal > 2. * available + EPS || (trial % 8 >= 4 && nominal > 2.)) {
        bands = 2;
    }
    let per_row = nominal / (2 * bands) as f64;
    let count = job
        .floor
        .get("row_counts")
        .map_or((per_row - EPS).ceil() as usize, |a| {
            a[0].as_u64().unwrap() as usize
        });
    if !(1..=64).contains(&count) || count as f64 + EPS < per_row {
        return Err("接触布局的设备数量不足或超出上限".into());
    }
    let (selected, phase) = select(s, bands, count, rate <= out + EPS, trial)?;
    let height = selected[0].height * bands as i32;
    let flows = |items: &Rates| {
        items
            .iter()
            .map(|(k, q)| (k.clone(), q / bands as f64))
            .collect::<Rates>()
    };
    let feed = flows(&plan.inputs_s);
    let output = flows(&plan.outputs_s);
    let offsets = selected
        .iter()
        .enumerate()
        .map(|(i, sec)| (sec, i as i32 * sec.height));
    let feeds = offsets
        .clone()
        .map(|(sec, y)| (y + sec.input, feed.clone()))
        .collect::<BTreeMap<_, _>>();
    let mut b = Board::default();
    let left = if bands == 2 && feed.len() == 2 && (phase / 3) % 5 < 4 {
        inlet::cross(&mut b, &feeds, height, phase / 3)?
    } else if bands == 2 {
        inlet::pair(&mut b, &feeds, phase / 15, 2)?
    } else {
        inlet::connect(&mut b, &feeds, height, phase)?
    } + 1;
    let end = left + count as i32 * s;
    // Vary pickup batches independently of lane geometry. Opposing hands
    // compete for the same arriving items even at equal average demand.
    let batches = if bands == 2 {
        [Some(2), Some(4), None]
    } else {
        [None, Some(2), Some(4)]
    };
    let batches = batches
        .into_iter()
        .filter(|&n| hand_load(&feed, true, n) <= (2 * count) as f64 + EPS)
        .collect::<Vec<_>>();
    let slot = if bands == 2 { phase / 15 } else { trial / 8 };
    let batch = *batches
        .get(slot % batches.len().max(1))
        .ok_or("进料臂吞吐不足")?;
    let mut centers = Vec::new();
    let mut rows = Vec::new();
    for (section, y) in offsets {
        rows.push(y + section.output);
        let mut first = end;
        let mut last = left;
        for i in 0..count {
            let x = left + i as i32 * s;
            for top in [y, y + section.height - s] {
                let p = P(x + s / 2, top + s / 2);
                b.machine(op, p, N)?;
                centers.push(p);
            }
            for (j, c) in section.hands.iter().enumerate() {
                let dx = if i % 2 == 0 { c.pos.0 } else { s - 1 - c.pos.0 };
                let p = P(x + dx, y + c.pos.1);
                if j % 2 == 0 {
                    last = last.max(p.0)
                } else {
                    first = first.min(p.0)
                }
                let attrs = batch
                    .filter(|_| j % 2 == 0)
                    .map_or_else(|| json!({}), |n| json!({"override_stack_size":n}));
                b.add(c.arm, p, c.d, attrs)?;
            }
        }
        link(&mut b, P(left, y + section.input), last, &feed)?;
        link(&mut b, P(first, y + section.output), end - 1, &output)?;
    }
    let width = merge(&mut b, end, &rows, product, rate <= out + EPS, phase)?;
    for (p, k, is_out) in b.ports.clone() {
        if !is_out {
            let id = b.occ[&p];
            crate::cell::limit_inventory(&mut b, id, &k, plan.inputs_s[&k], &[]);
            let inlet = (plan.inputs_s[&k] / plan.belts.input.speed(data()) - EPS).ceil() as usize;
            b.entities[id].attrs["belt_stack_size_override"] =
                json!(stacks[&k].div_ceil(bands).max(inlet));
        }
    }
    let size = P(width, height);
    crate::fabric::check_grid(size)?;
    let tracks = feeds
        .keys()
        .zip(&rows)
        .map(|(&a, &z)| [a, z])
        .collect::<Vec<_>>();
    crate::power::guard::cover_tracks(&mut b, job, left..end, &tracks)?;
    let required = op.runs_s;
    let cell = Cell {
        board: Board::default(),
        inputs: vec![],
        outputs: vec![],
        origin: P(0, 0),
        size,
        step: 0,
        count: centers.len(),
        required,
        services: vec![Service {
            step: 0,
            required,
            centers,
        }],
    };
    let draft = Draft {
        b,
        size,
        links: Vec::new(),
        offsets: vec![P(0, 0)],
    };
    Ok((cell, draft, count))
}
