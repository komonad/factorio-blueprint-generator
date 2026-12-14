//! A cold start uses a direct burner feed. The feed circuit measures the tower
//! and the thermal check follows only orthogonal pipe connections.

use crate::board::*;
use crate::catalog::data;
use crate::fabric::Link;
use crate::plan::{Answer, Job, Plan, EPS};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[path = "heat/compact.rs"]
mod compact;
#[path = "heat/crossings.rs"]
mod crossings;
#[path = "heat/forest.rs"]
mod forest;
#[path = "heat/ignition.rs"]
pub(crate) mod ignition;
#[path = "heat/prime.rs"]
mod prime;
#[path = "heat/regulator.rs"]
pub(crate) mod regulator;
#[path = "heat/self_fueled.rs"]
pub(crate) mod self_fueled;
#[path = "heat/tree.rs"]
mod tree;
pub(crate) use compact::startup;
pub(crate) use crossings::Crossings;
use tree::Grid;

fn add_tower(b: &mut Board, p: P, row: i32, fuel: &str) -> Answer<()> {
    let signal = json!({"type":"virtual","name":"signal-T"});
    b.port(P(0, row), fuel, false)?;
    let arm = b.add("burner-inserter", P(1, row), W, json!({}))?;
    b.tag(P(1, row), fuel);
    let tower = b.add(
        TOWER,
        p,
        N,
        json!({"control_behavior":{"read_temperature":true,"temperature_signal":signal}}),
    )?;
    b.wire(tower, arm, 1);
    Ok(())
}

pub fn reserve(b: &mut Board, size: P, plan: &Plan, trial: usize, job: &Job) -> Answer<()> {
    let t = &data().thermal;
    let load = heating(b);
    let mut fuels = ["solid-fuel", "rocket-fuel", "coal"];
    fuels.sort_by_key(|s| job.input_limits_s.contains_key(*s));
    let k = fuels
        .into_iter()
        .find(|s| {
            !plan.inputs_s.contains_key(*s)
                && !plan.processes.iter().any(|op| op.outputs.contains_key(*s))
                && job
                    .input_limits_s
                    .get(*s)
                    .is_none_or(|v| load / t.fuels[*s] / t.effectivity < *v + EPS)
        })
        .ok_or("没有可供独立计量的供热燃料")?;
    if load > 2. * t.watts {
        return Err("供热功率超过相邻双塔的上限".into());
    }
    let count = if load * 1.5 + plan.processes.len() as f64 * 800_000. > t.watts {
        2
    } else {
        1
    };
    if count * 3 > size.1 {
        return Err("热源供料端口数量不足".into());
    }
    let start = ((size.1 - count * 3) * [2, 1, 3, 0, 4][trial % 5]) / 4 + 1;
    for n in 0..count {
        let p = P(3, start + n * 3);
        let y = p.1
            + if count == 1 {
                0
            } else if n == 0 {
                1
            } else {
                -1
            };
        add_tower(b, p, y, k)?;
    }
    Ok(())
}

/// Paired towers exchange heat through their touching faces. Put both fuel
/// ports at their shared edge so each arm reaches its own temperature sensor.
fn paired(b: &Board, size: P, offset: i32) -> Option<Board> {
    let p = b.entities.iter().find(|e| e.name == TOWER)?.pos;
    let q = p + P(0, 3 * offset);
    let fuel = &b.ports.first()?.1;
    if !square(q, 3).all(|u| u.inside(size) && !b.occ.contains_key(&u)) {
        return None;
    }
    let mut next = b.clone();
    for x in 0..=1 {
        let old = P(x, p.1);
        let moved = P(x, p.1 + offset);
        let i = next.occ.remove(&old)?;
        if next.occ.insert(moved, i).is_some() {
            return None;
        }
        next.entities[i].pos = moved;
    }
    next.ports[0].0 .1 += offset;
    add_tower(&mut next, q, p.1 + 2 * offset, fuel).ok()?;
    Some(next)
}

fn heating(b: &Board) -> f64 {
    let rates = &data().heat_watts;
    b.entities
        .iter()
        .map(|e| rates.get(&e.name).copied().unwrap_or_default())
        .sum()
}

fn sources(b: &Board) -> (BTreeSet<P>, BTreeSet<P>) {
    let mut ports = BTreeSet::new();
    let mut hot = BTreeSet::new();
    for e in b.entities.iter().filter(|e| e.name == TOWER) {
        hot.extend(e.tiles());
        for &(dx, dy, d) in &data().thermal.ports {
            ports.insert((e.pos + P(dx, dy)).step(d as u8 / 4, 1));
        }
    }
    (ports, hot)
}

#[path = "heat/clearance.rs"]
mod clearance;
pub use clearance::{prepare, Clearance};

fn terminals(b: &Board, links: &[Link]) -> BTreeSet<P> {
    let mut guard = BTreeSet::new();
    for l in links {
        if l.from.next() != l.to.p {
            guard.extend([l.from.next(), l.to.before()]);
        }
    }
    for &(p, ref k, out) in &b.ports {
        if data().is_fluid(k) {
            guard.insert(p.step(if out { W } else { E }, 1));
        }
    }
    guard
}

fn install(b: &mut Board, tree: &BTreeSet<P>, options: &Crossings) -> Answer<()> {
    options.apply(b, tree)?;
    for &p in tree {
        b.add(HEAT, p, N, json!({}))?;
    }
    Ok(())
}

pub fn grow(b: &mut Board, size: P, links: &[Link], extra: &[P]) -> Answer<()> {
    let mut guard = BTreeSet::new();
    let mut contacts = extra.to_vec();
    let mut fixed = BTreeSet::new();
    if !links.is_empty() {
        guard = terminals(b, links);
        contacts.extend(&guard);
        for l in links {
            fixed.extend([l.from.p, l.to.p]);
        }
        for (p, d, _) in &b.faces {
            if b.get(*p).is_some_and(|e| e.name == "pipe") {
                guard.insert(p.step(*d, 1));
            }
        }
    }
    let options = Crossings::new(b, &fixed);
    let plan = Grid::new(b, size, &options, &guard, &contacts, BTreeSet::new()).plan(&options)?;
    install(b, &plan.tree, &options)
}

#[path = "heat/banks.rs"]
mod banks;
pub fn route(b: &mut Board, size: P, links: &[Link], job: &Job, trial: usize) -> Answer<usize> {
    banks::route(b, size, links, job, trial)
}

/// Material paths are tentative until their mouths and all fixed machines
/// have heat. A failed crossing returns only the blocking tiles to the router.
fn solve(b: &mut Board, size: P, links: &[Link], job: &Job, trial: usize) -> Answer<usize> {
    negotiate(b, size, links, job, trial, true)
}

pub(crate) fn negotiate(
    b: &mut Board,
    size: P,
    links: &[Link],
    job: &Job,
    trial: usize,
    compact_tree: bool,
) -> Answer<usize> {
    let mut base = b.clone();
    let guard = terminals(&base, links);
    if compact_tree && trial % 3 == 1 {
        let mut early = base.clone();
        if grow(&mut early, size, links, &[]).is_ok() {
            base = early;
        }
    }
    let soft = matches!(trial % 4, 1 | 2);
    let mut prices = BTreeMap::new();
    if soft {
        for p in rect(P(1, 0), P(size.0 - 1, size.1)) {
            if !base.occ.contains_key(&p) {
                prices.insert(p, 18);
            }
        }
    }
    let mut rounds = 0;
    for pass in 0..if compact_tree { 6 } else { 14 } {
        let mut next = base.clone();
        let seed = job.seed.wrapping_add((trial + pass) as u32);
        rounds += crate::fabric::priced(&mut next, size, links, seed, &prices)?;
        crossings::open(&mut next)?;
        crate::power::construction(&mut next, size, job)?;
        let movable = next
            .occ
            .keys()
            .filter(|p| !base.occ.contains_key(p) && !guard.contains(p))
            .copied()
            .collect();
        let options = Crossings::new(&next, &BTreeSet::new());
        let plan =
            Grid::new(&next, size, &options, &BTreeSet::new(), &[], movable).plan(&options)?;
        if plan.displace.is_empty() {
            install(&mut next, &plan.tree, &options)?;
            next.open_spans()?;
            if compact_tree {
                compact::refine(&mut next, size)?;
            } else if !base.heat_clearance.is_empty() {
                forest::refine(&mut next, &base, size)?;
                prime::connect(&mut next)?;
                ignition::monitor(&mut next)?;
            }
            *b = next;
            return Ok(rounds);
        }
        for p in plan.displace {
            if soft && pass < 4 {
                *prices.entry(p).or_default() += 75;
            } else {
                base.reserved.insert(p);
            }
        }
    }
    Err("热管与物料路径无法同时连通".into())
}

pub fn finish(b: &mut Board) -> Answer<Value> {
    let t = &data().thermal;
    let demand = heating(b);
    let (ports, mut hot) = sources(b);
    let pipes: BTreeSet<_> = b
        .entities
        .iter()
        .filter(|e| e.name == HEAT)
        .map(|e| e.pos)
        .collect();
    hot.extend(&pipes);
    for e in &b.entities {
        if data().heat_watts.get(&e.name).is_some_and(|v| *v > 0.)
            && !e.contact().any(|p| hot.contains(&p))
        {
            return Err(format!("{} {:?} 缺少热管接触", e.name, e.pos));
        }
    }
    let mut steps = BTreeMap::new();
    let mut queue = VecDeque::new();
    for &p in ports.intersection(&pipes) {
        steps.insert(p, 1);
        queue.push_back(p);
    }
    while let Some(p) = queue.pop_front() {
        let d = steps[&p];
        for n in p.neighbors() {
            if pipes.contains(&n) && !steps.contains_key(&n) {
                steps.insert(n, d + 1);
                queue.push_back(n);
            }
        }
    }
    if steps.len() != pipes.len() {
        return Err("存在未接入供热网络的热管".into());
    }
    let n = b.entities.iter().filter(|e| e.name == TOWER).count();
    if demand > t.watts * n as f64 {
        return Err("供热功率不足".into());
    }
    let longest = steps.values().max().copied().unwrap_or_default();
    let c = ((t.freezing + 30. + longest as f64 * (1. + demand / 15e6)) / 10.).ceil() * 10.;
    if c >= t.maximum {
        return Err("最远热管温差超过允许范围".into());
    }
    for e in b
        .entities
        .iter_mut()
        .filter(|e| e.name == "burner-inserter")
    {
        e.attrs["control_behavior"] = json!({"circuit_enabled":true,"circuit_condition":{
            "first_signal":{"type":"virtual","name":"signal-T"},"comparator":"<","constant":c as i32}});
    }
    let k = &b.ports[0].1;
    Ok(
        json!({"watts":demand,"sources":n,"pipes":pipes.len(),"setpoint_c":c,"longest_path":longest,
        "estimated_startup_s":startup(demand,n,steps.values().copied()),"fuel":k,"fuel_per_s":demand/t.fuels[k]/t.effectivity}),
    )
}

#[cfg(test)]
#[path = "heat/tests.rs"]
mod tests;
