//! Deterministic sampling of large shared-strip layouts. Each trial owns its
//! random stream, so revisiting a retained trial does not replay earlier draws.

use super::{layout, strips, Answer, Graph, Job, Placement, Plan};
use crate::catalog::data;
use crate::plan::EPS;
use serde_json::{json, Value};
use std::collections::BTreeMap;
mod screen;

pub(crate) fn large(job: &Job, plan: &Plan) -> bool {
    job.design.is_empty()
        && job.floor.is_empty()
        && job.allocation.is_empty()
        && !data().heating.contains(&plan.surface)
        && plan.processes.len() >= 3
        && plan
            .processes
            .iter()
            .map(|p| (p.runs_s / p.capacity(job.towers) - EPS).ceil())
            .sum::<f64>()
            >= 48.
}

struct Stream(u64);

impl Stream {
    fn new(seed: u32, trial: usize) -> Self {
        Self((u64::from(seed) << 32) ^ trial as u64)
    }

    fn word(&mut self) -> u32 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut n = self.0;
        n = (n ^ (n >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        n = (n ^ (n >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((n ^ (n >> 31)) >> 32) as u32
    }

    fn range(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * (f64::from(self.word()) / 4294967296.)
    }

    fn choose<T: Copy>(&mut self, values: &[T]) -> T {
        values[((u64::from(self.word()) * values.len() as u64) >> 32) as usize]
    }
}

fn prefers(job: &Job, key: &str) -> bool {
    job.objective == key
        || job
            .optimize
            .iter()
            .any(|o| o == key || o.get(key).is_some())
}

fn policy(job: &Job, trial: usize, r: &mut Stream) -> Job {
    let mut candidate = job.clone();
    let focus = prefers(job, "area") || prefers(job, "occupancy");
    let conservative = trial % 3 != 2;
    let towers = job.towers.min(if conservative { 7 } else { 8 });
    let objective = match job.objective.as_str() {
        "balanced" if focus => "area",
        "arms" | "cost" | "inputs" => job.objective.as_str(),
        _ if focus => "area",
        _ => "arms",
    };
    let design = json!({
        "shared":true,"objective":objective,
        "fold":true,"star":true,
        "pair":true,"pair_bus":trial%5!=4,"independent_feeds":trial%7!=6,
        "individual":true,"pool_capacity":true,
        "reserve":r.choose(&[0.06,0.06,0.08,0.10]), "towers":towers,
        "feed_mode":r.choose(&["counter","counter","forward"]),
        "bridge":if trial%5==3{8}else{0},
        "casters":usize::from(trial%6==5),
        "islands":trial%5==2,
        "opposed":r.choose(&[1,1,1,2]),
        "outlets":r.choose(&[4,5,5,6]),
        "bulk_outlets":r.choose(&[5,5,6]),
    });
    candidate.design.extend(design.as_object().unwrap().clone());
    candidate
}

/// A row near its nominal speed limit can lose a whole beacon to a bend or
/// substation. Measure the effect on its operation before adding more cores.
fn protect(job: &mut Job, plan: &Plan, graph: &Graph, trial: usize) -> bool {
    let nominal = job.design["towers"].as_u64().unwrap() as usize;
    if nominal < 3 || trial % 4 == 3 {
        return false;
    }
    let budget = nominal.saturating_sub([2, 1, 2, 0][trial % 4]);
    let mut exposure = BTreeMap::<&str, (f64, usize)>::new();
    for block in &graph.blocks {
        if block.kind != "row" {
            continue;
        }
        let Some(item) = block.details["item"].as_str() else {
            continue;
        };
        if data().is_fluid(item) {
            continue;
        }
        let s = &block.cell;
        let op = &plan.processes[s.step];
        let Some(line) = s.services.iter().find(|v| v.step == s.step) else {
            continue;
        };
        let count = line.centers.len();
        let ratio = line.required / (op.capacity(budget) * count as f64);
        if ratio <= 0.985 || count == 0 {
            continue;
        }
        let v = exposure.entry(item).or_insert((0., s.step));
        v.0 += (ratio - 0.985) * count as f64;
    }
    let mut by_pressure = exposure.into_iter().collect::<Vec<_>>();
    by_pressure.sort_by(|(_, a), (_, b)| b.0.total_cmp(&a.0));
    let choices = by_pressure
        .into_iter()
        .take(4)
        .map(|(item, (_, step))| {
            let p = &plan.processes[step];
            let buffer = (p.capacity(nominal) / p.capacity(budget) * 1.015 - 1.).min(0.32);
            json!([item, "reserve", buffer])
        })
        .collect::<Vec<_>>();
    if choices.is_empty() {
        return false;
    }
    job.design.insert("choices".into(), Value::Array(choices));
    true
}

fn row_count(
    job: &Job,
    g: &Graph,
    gap: i32,
    aisle: i32,
    border: i32,
    aspect: f64,
    trial: usize,
) -> usize {
    let dims = g
        .blocks
        .iter()
        .filter(|c| !matches!(c.kind, "goal" | "fork" | "join"))
        .map(strips::core)
        .collect::<Vec<_>>();
    if dims.is_empty() {
        return 1;
    }
    let mut pitches = dims.iter().map(|d| d.height + 3).collect::<Vec<_>>();
    pitches.sort_unstable();
    let pitch = f64::from(pitches[pitches.len() / 2] + pitches[(pitches.len() - 1) / 2]) * 0.5;
    let span = |h: i32| {
        if h > 11 {
            (h + 2 * aisle + 7) / (8 + aisle)
        } else {
            1
        }
    };
    let least = dims.iter().map(|d| span(d.height)).max().unwrap() as usize;
    let demand = dims
        .iter()
        .map(|d| f64::from(d.width + gap) * f64::from(span(d.height)))
        .sum::<f64>();
    let area = dims
        .iter()
        .map(|d| f64::from(d.width + gap) * pitch.max(f64::from(d.height + 3)))
        .sum::<f64>();
    let natural = (area / (pitch * pitch * aspect)).sqrt().round_ties_even();
    let mut rows = natural as usize;
    if let Some(h) = job.max_interface {
        rows = rows.min((f64::from(h - 2 * border + 3) / pitch).floor().max(1.) as usize);
    }
    if let Some(w) = job.max_depth {
        rows = rows.max((demand / f64::from(w)).ceil() as usize);
    }
    let limit = dims.len().max(least);
    if prefers(job, "area") || prefers(job, "occupancy") {
        let widest = dims.iter().map(|d| d.width).max().unwrap() as f64;
        let predicted = |n: usize| {
            let w =
                (demand / n as f64 - f64::from(gap)).ceil().max(widest) + f64::from(2 * border + 2);
            let h = n as f64 * pitch + f64::from(2 * border - 3);
            let overflow = job
                .max_interface
                .map_or(0., |x| (h - f64::from(x)).max(0.) * w)
                + job.max_depth.map_or(0., |x| (w - f64::from(x)).max(0.) * h);
            w * h + 4. * overflow + (n.abs_diff(rows) as f64) * pitch * 0.5
        };
        let mut options = (least..=limit).collect::<Vec<_>>();
        options.sort_by(|&a, &b| predicted(a).total_cmp(&predicted(b)));
        let top = options
            .len()
            .min(if job.max_interface.is_some() || job.max_depth.is_some() {
                3
            } else {
                7
            });
        rows = options[trial % top];
    }
    rows.clamp(least, limit)
}

fn fit(job: &mut Job, g: &Graph, trial: usize, r: &mut Stream) {
    let narrow = prefers(job, "interface_width");
    let area = prefers(job, "area") || prefers(job, "occupancy");
    let gap = r.choose(if area { &[3, 3, 3, 4] } else { &[3, 4, 4, 5] });
    let border = 3;
    let aisle = 5;
    let aspect = if let Some(cap) = job
        .constraints
        .get("max_aspect_ratio")
        .and_then(Value::as_f64)
    {
        r.range((0.8 * cap).max(1.), cap)
    } else if narrow {
        r.range(2.65, 3.45)
    } else {
        r.range(2., 3.35)
    };
    let rows = row_count(job, g, gap, aisle, border, aspect, trial);
    let anneal = (g.blocks.len() * if area { 430 } else { 690 }).clamp(24000, 120000);
    let floor = json!({
        "rows":rows, "gap":gap, "aisle":aisle, "border":border,
        "aspect":aspect, "seed":r.word() >> 1,
        "anneal":anneal,"restarts":2,"rounds":175,
        "align":false,"squeeze":false,"stitch":true,"interlock":false,"contour":false,
        "reverse":true,"regional":true,"supply_order":false,
        "inventory":false,"escape":2,"trim":r.choose(&[2,4,6]),
        "intake":r.range(0.48,0.83),"inset":r.range(0.30,0.56),
        "crop":[0,0,border,0],
        "exchange":r.choose(&[0.80,0.85,0.92,1.0]),
        "spines":r.choose(&[0.,0.5,0.85]),
        "trunk":r.choose(&[14,17,22]),"through":"full",
        "source_capacity":r.choose(&[204,210,222]),
        "source_saving":r.choose(&[4,9,14]),
        "balance_ports":true,"inlet_reserve":r.choose(&[0.015,0.025,0.05]),
        "residual":if trial%4==1{"all"}else{"tight"},"collect":true
    });
    job.floor.extend(floor.as_object().unwrap().clone());
}

pub(crate) fn draft(job: &Job, demand: &Plan, trial: usize) -> Answer<(Job, Graph, Placement)> {
    let mut rng = Stream::new(job.seed, trial);
    let mut candidate = policy(job, trial, &mut rng);
    let mut graph = crate::synthesis::lower(&candidate, demand, trial)?;
    if protect(&mut candidate, demand, &graph, trial) {
        graph = crate::synthesis::lower(&candidate, demand, trial)?;
    }
    crate::discharge::stage(&mut graph, &candidate, demand)?;
    let mut winner = None;
    let mut last = String::new();
    for variant in 0..3 {
        let mut proposal = candidate.clone();
        let mut g = graph.clone();
        fit(&mut proposal, &g, trial.wrapping_add(variant), &mut rng);
        let attempt = layout(&proposal, demand, &mut g, trial).and_then(|p| {
            let score = screen::score(&proposal, demand, &g, &p, trial)?;
            Ok((score, (proposal, g, p)))
        });
        match attempt {
            Ok((score, draft)) => {
                if winner.as_ref().is_none_or(|(old, _)| score < *old) {
                    winner = Some((score, draft));
                }
            }
            Err(e) => last = e,
        }
        if variant >= 1 && winner.is_some() {
            break;
        }
    }
    winner.map(|(_, result)| result).ok_or(last)
}
