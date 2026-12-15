//! Split pressure domains on a routed supply tree. Factorio measures the
//! occupied rectangle, including the distance between underground mouths.
use crate::{
    board::*,
    geometry::fluid_sockets,
    plan::{Answer, Job, Plan},
};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const LIMIT: i32 = 300;
pub(crate) const GAME_LIMIT: i32 = 320;
const _: () = assert!(LIMIT <= GAME_LIMIT);

mod bank;
mod route;
#[cfg(test)]
mod tests;

pub(crate) const PUMP_RATE: f64 = 1200.;
const END: &str = "pipe-to-ground";
type Points = BTreeSet<P>;

#[derive(Clone, Copy, Debug)]
struct Bounds {
    lo: P,
    hi: P,
}
impl Bounds {
    fn of(nodes: &Points) -> Self {
        let p = nodes.first().copied().unwrap_or_default();
        nodes.iter().fold(Self { lo: p, hi: p }, |r, &q| r.with(q))
    }
    fn with(self, p: P) -> Self {
        Self {
            lo: P(self.lo.0.min(p.0), self.lo.1.min(p.1)),
            hi: P(self.hi.0.max(p.0), self.hi.1.max(p.1)),
        }
    }
    fn extent(self) -> i32 {
        let delta = self.hi - self.lo;
        1 + delta.0.max(delta.1)
    }
}

fn faces(e: &Entity, d: u8) -> bool {
    matches!(e.name.as_str(), "pipe" | FLUID) || (e.name == END && e.d == d)
}

struct Graph {
    edges: BTreeMap<P, Vec<P>>,
}

impl Graph {
    fn read(b: &Board) -> Answer<Self> {
        let mut edges = BTreeMap::new();
        for e in &b.entities {
            if !matches!(e.name.as_str(), "pipe" | FLUID | END) {
                continue;
            }
            let p = e.pos;
            let mut next = Vec::new();
            for d in [N, E, S, W] {
                let q = p.step(d, 1);
                if faces(e, d) && b.get(q).is_some_and(|z| faces(z, (d + 2) % 4)) {
                    next.push(q);
                }
            }
            edges.insert(p, next);
        }
        let mut paired = Points::new();
        for t in b.tunnels.iter().filter(|t| t.layer == 3) {
            if !(1..=10).contains(&t.a.distance(t.b))
                || t.a.step(t.d, t.a.distance(t.b)) != t.b
                || t.inside().any(|q| {
                    b.get(q)
                        .is_some_and(|e| e.name == END && e.d % 2 == t.d % 2)
                })
                || ![(t.a, (t.d + 2) % 4), (t.b, t.d)].iter().all(|&(p, d)| {
                    b.get(p).is_some_and(|e| e.name == END && e.d == d) && paired.insert(p)
                })
            {
                return Err(format!("地下管道配对错误 {:?} {:?}", t.a, t.b));
            }
            edges.get_mut(&t.a).unwrap().push(t.b);
            edges.get_mut(&t.b).unwrap().push(t.a);
        }
        if let Some(e) = b
            .entities
            .iter()
            .find(|e| e.name == END && !paired.contains(&e.pos))
        {
            return Err(format!("地下管道缺少配对 {:?}", e.pos));
        }
        Ok(Self { edges })
    }

    fn flood(&self, root: P, skip: &[P]) -> Points {
        let mut visited = Points::new();
        let mut stack = vec![root];
        while let Some(p) = stack.pop() {
            if !skip.contains(&p) && visited.insert(p) {
                stack.extend(self.edges[&p].iter().copied());
            }
        }
        visited
    }

    fn over(&self, limit: i32) -> Vec<Points> {
        let mut visited = Points::new();
        let mut result = Vec::new();
        for &p in self.edges.keys() {
            if visited.contains(&p) {
                continue;
            }
            let group = self.flood(p, &[]);
            visited.extend(&group);
            if Bounds::of(&group).extent() > limit {
                result.push(group);
            }
        }
        result
    }
}

pub(crate) fn check(b: &Board, limit: i32) -> Answer<()> {
    if let Some(nodes) = Graph::read(b)?.over(limit).first() {
        let Bounds { lo, hi } = Bounds::of(nodes);
        return Err(format!("流体管网超出 {limit} 格范围 {lo:?} 至 {hi:?}"));
    }
    Ok(())
}

struct Supply {
    name: String,
    feeds: Points,
    protected: Points,
    loads: BTreeMap<P, Vec<(P, f64)>>,
}

impl Supply {
    fn read(b: &Board, plan: &Plan, nodes: &Points) -> Answer<Self> {
        let mut feeds = Points::new();
        let mut fluids = BTreeSet::new();
        for &p in nodes {
            let e = b.get(p).unwrap();
            if e.name == FLUID {
                let settings = &e.attrs["infinity_settings"];
                if settings["mode"] != "at-least" {
                    return Err(format!("排液管网超出 {LIMIT} 格范围"));
                }
                feeds.insert(p);
                fluids.insert(settings["name"].as_str().ok_or("流体入口缺少设置")?);
            }
        }
        if fluids.len() != 1 {
            return Err(format!("超出 {LIMIT} 格的管网缺少单一流体供给"));
        }
        let name = fluids.pop_first().unwrap().to_owned();
        let mut protected = feeds.clone();
        protected.extend(b.openings.keys());
        protected.extend(&b.heat_clearance);
        protected.extend(b.faces.iter().map(|(p, _, _)| *p));
        for w in &b.wires {
            protected.extend([w[0], w[2]].map(|n| b.entities[n - 1].pos));
        }
        let mut loads = BTreeMap::<P, Vec<(P, f64)>>::new();
        for e in &b.entities {
            if e.name == "pump" || e.name.ends_with("-valve") || e.name == "storage-tank" {
                protected.extend(e.contact());
            }
            if e.recipe.is_empty() {
                continue;
            }
            for s in fluid_sockets(&e.name, &e.recipe, e.d)? {
                let p = e.pos + P(s.dx, s.dy);
                protected.insert(p);
                if !nodes.contains(&p) || !faces(b.get(p).unwrap(), (s.direction + 2) % 4) {
                    continue;
                }
                if !s.inlet || s.fluid != name {
                    return Err(format!("管网 {name} 中存在反向或异种流体接口 {p:?}"));
                }
                let op = plan
                    .processes
                    .iter()
                    .find(|op| op.recipe == e.recipe)
                    .ok_or("未识别的用液工序")?;
                let tower_count = crate::towers::coverage_at(b, e.pos, e.size.0);
                let rate =
                    op.capacity(tower_count) * op.inputs.get(&name).ok_or("工序未使用该流体")?;
                loads.entry(p).or_default().push((e.pos, rate));
            }
        }
        Ok(Self {
            name,
            feeds,
            protected,
            loads,
        })
    }

    fn flow(&self, nodes: &Points) -> f64 {
        // Shared fluid boxes can expose several sockets on a single machine.
        let mut machines = Points::new();
        self.loads
            .iter()
            .filter(|(p, _)| nodes.contains(p))
            .flat_map(|(_, v)| v)
            .filter_map(|&(p, q)| machines.insert(p).then_some(q))
            .sum()
    }
}

struct Cut {
    pair: [P; 2],
    d: u8,
    flow: f64,
}

fn cuts(b: &Board, g: &Graph, nodes: &Points, supply: &Supply) -> Vec<Cut> {
    cutsets(b, g, nodes, supply, false)
}

fn cutsets(b: &Board, g: &Graph, nodes: &Points, supply: &Supply, bank: bool) -> Vec<Cut> {
    let mut choices = Vec::new();
    let root = *supply.feeds.first().unwrap();
    for &a in nodes {
        let free = |p: &P| !supply.protected.contains(p) && g.edges[p].len() == 2;
        if !free(&a) {
            continue;
        }
        for &z in &g.edges[&a] {
            if a >= z || !free(&z) {
                continue;
            }
            let e = b.get(a).unwrap();
            let q = b.get(z).unwrap();
            if e.name != q.name
                || (e.name != "pipe"
                    && !(bank && e.name == END && e.pos.step(e.d, -a.distance(z)) == z))
            {
                continue;
            }
            let Some(d) = [N, E, S, W].into_iter().find(|&d| {
                a.step(d, a.distance(z)) == z
                    && (bank
                        || g.edges[&a].contains(&a.step(d, -1))
                            && g.edges[&z].contains(&z.step(d, 1)))
            }) else {
                continue;
            };
            let head = g.flood(root, &[a, z]);
            if Bounds::of(&head).extent() > LIMIT || !supply.feeds.is_subset(&head) {
                continue;
            }
            let mut downstream = nodes.difference(&head).copied().collect::<Points>();
            downstream.remove(&a);
            downstream.remove(&z);
            if downstream.is_empty() || Bounds::of(&downstream).extent() > LIMIT {
                continue;
            }
            let flow = supply.flow(&downstream);
            if (!bank && flow > PUMP_RATE) || flow <= 0. {
                continue;
            }
            let d = if head.contains(&a.step(d, -1)) {
                d
            } else {
                (d + 2) % 4
            };
            choices.push(Cut {
                pair: [a, z],
                d,
                flow,
            });
        }
    }
    choices.sort_by(|a, b| a.flow.total_cmp(&b.flow));
    choices
}

fn remove(b: &mut Board, pair: [P; 2]) {
    b.remove_unwired(&Points::from(pair));
    for ps in b.pipes.values_mut().chain(b.terminals.values_mut()) {
        ps.retain(|p| !pair.contains(p));
    }
    b.tunnels
        .retain(|t| t.layer != 3 || (!pair.contains(&t.a) && !pair.contains(&t.b)));
}

fn pump(b: &mut Board, at: P, d: u8, name: &str) -> Answer<()> {
    b.add("pump", at, d, json!({}))?;
    b.tag(at, name);
    Ok(())
}

pub(crate) fn stage(b: &mut Board, size: P, plan: &Plan, job: &Job) -> Answer<(P, P)> {
    if size.0.max(size.1) <= LIMIT {
        return Ok((size, P(0, 0)));
    }
    let graph = Graph::read(b)?;
    let over = graph.over(LIMIT);
    if over.is_empty() {
        return Ok((size, P(0, 0)));
    }
    for nodes in over {
        let supply = Supply::read(b, plan, &nodes)?;
        let candidates = cuts(b, &graph, &nodes, &supply);
        let Some(cut) = candidates.first() else {
            bank::install(b, &graph, size, job, &supply, &nodes)?;
            continue;
        };
        remove(b, cut.pair);
        pump(b, cut.pair[1], cut.d, &supply.name)?;
    }
    let (lo, hi) = b.bounds();
    let shift = P(0, (-lo.1).max(0));
    if shift.1 != 0 {
        let mut moved = Board::default();
        moved.append(b, shift)?;
        moved.power_reserve = b.power_reserve.iter().map(|&p| p + shift).collect();
        *b = moved;
    }
    Ok((P(size.0, size.1.max(hi.1) + shift.1), shift))
}
