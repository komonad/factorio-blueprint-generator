//! Logical paths price a split or merge before its physical location is known.

use super::{Answer, Endpoint, Graph};
use crate::catalog::data;
use std::collections::VecDeque;

#[derive(Clone, Copy)]
pub(super) enum Origin {
    Local(Endpoint),
    External(Endpoint),
}

pub(super) struct Path {
    pub start: Origin,
    pub end: Endpoint,
    pub weight: f64,
    pub share: f64,
    pub direction_weight: f64,
}

#[derive(Default, Clone, Copy)]
pub(super) struct Demand {
    pub intake: f64,
    pub exit: f64,
    pub raw_rate: f64,
}

#[derive(Clone, Copy)]
pub(super) struct Distance {
    pub depth: f64,
    pub y: f64,
}

pub(super) struct Topology<'a> {
    pub g: &'a Graph,
    pub shelves: Vec<usize>,
    pub goals: Vec<usize>,
    pub nodes: Vec<usize>,
    pub paths: Vec<Path>,
    pub demand: Vec<Demand>,
    parents: Vec<Vec<usize>>,
    children: Vec<Vec<usize>>,
}

pub(super) fn junction(kind: &str) -> bool {
    matches!(kind, "fork" | "join")
}

impl<'a> Topology<'a> {
    pub fn new(g: &'a Graph) -> Answer<Self> {
        let n = g.blocks.len();
        let (mut shelves, mut goals, mut nodes) = (Vec::new(), Vec::new(), Vec::new());
        for (i, b) in g.blocks.iter().enumerate() {
            if junction(b.kind) {
                nodes.push(i);
            } else if b.kind == "goal" {
                goals.push(i);
            } else {
                shelves.push(i);
            }
        }
        if shelves.is_empty() {
            return Err("没有可放置的生产单元".into());
        }
        let mut out = vec![Vec::new(); n];
        let mut incoming = vec![Vec::new(); n];
        let mut children = vec![Vec::new(); n];
        let mut parents = vec![Vec::new(); n];
        for &(a, z) in &g.edges {
            out[a.owner].push(z);
            incoming[z.owner].push(a);
            children[a.owner].push(z.owner);
            parents[z.owner].push(a.owner);
        }
        let mut paths = Vec::new();
        let mut demand = vec![Demand::default(); n];
        let mut expand = |start: Origin, end: Endpoint| {
            let mut stack = vec![(end, 1.0, 1.0, 1.0)];
            let mut seen = vec![false; n];
            while let Some((to, weight, share, direction_weight)) = stack.pop() {
                let i = to.owner;
                if junction(g.blocks[i].kind) {
                    if seen[i] {
                        continue;
                    }
                    seen[i] = true;
                    let branches = out[i].len();
                    let discount = if branches > 1 { 0.75 } else { 0.86 };
                    for &other in out[i].iter().rev() {
                        stack.push((
                            other,
                            weight * discount,
                            share / branches as f64,
                            direction_weight * 0.75,
                        ));
                    }
                    continue;
                }
                let rate = |k: &str, qty: f64| 0.5 + qty / data().belt_rate(k);
                match start {
                    Origin::External(t) => {
                        let feed = g.sink(t);
                        demand[i].intake += share * rate(&feed.name, feed.rate);
                        demand[i].raw_rate += g.sink(to).rate;
                    }
                    _ => {}
                }
                paths.push(Path {
                    start,
                    end: to,
                    weight,
                    share,
                    direction_weight,
                });
            }
        };
        for &(a, z) in &g.edges {
            if !junction(g.blocks[a.owner].kind) {
                expand(Origin::Local(a), z);
            }
        }
        for &z in &g.external {
            expand(Origin::External(z), z);
        }
        // Outlet demand is divided by the fan-in of each merge, independently
        // of the forward fan-out used to price input banks.
        for &(a, z) in &g.edges {
            if g.blocks[z.owner].kind != "goal" {
                continue;
            }
            let flow = g.source(a);
            let mut queue = vec![(a, 0.5 + flow.rate / data().belt_rate(&flow.name))];
            let mut visited = vec![false; n];
            while let Some((p, mass)) = queue.pop() {
                let i = p.owner;
                if !junction(g.blocks[i].kind) {
                    demand[i].exit += mass;
                    continue;
                }
                if std::mem::replace(&mut visited[i], true) {
                    continue;
                }
                for &prev in incoming[i].iter().rev() {
                    queue.push((prev, mass / incoming[i].len() as f64));
                }
            }
        }
        Ok(Self {
            g,
            shelves,
            goals,
            nodes,
            paths,
            demand,
            parents,
            children,
        })
    }

    /// Reverse levels are measured on the solid transport graph. A recycling
    /// loop retains a neutral center if it lacks a fully resolved successor.
    pub fn distances(&self, pitch: f64, height: f64) -> Vec<Distance> {
        let mut pos = vec![Distance { depth: 0., y: 0.5 }; self.g.blocks.len()];
        let mut remaining = self.children.iter().map(Vec::len).collect::<Vec<_>>();
        let mut queue = remaining
            .iter()
            .enumerate()
            .filter_map(|(i, &d)| (d == 0).then_some(i))
            .collect::<VecDeque<_>>();
        let mut fixed = vec![false; pos.len()];
        for (j, &id) in self.goals.iter().enumerate() {
            let y = (j as f64 + 0.5) / self.goals.len() as f64;
            pos[id].y = y;
            for (k, &source) in self.parents[id].iter().enumerate() {
                if self.g.blocks[source].kind != "row" {
                    continue;
                }
                let dy = k as f64 - (self.parents[id].len() as f64 - 1.) / 2.;
                pos[source] = Distance {
                    depth: 1.,
                    y: y + dy * pitch / height,
                };
                fixed[source] = true;
            }
        }
        while let Some(i) = queue.pop_front() {
            let next = &self.children[i];
            if !fixed[i] {
                let gap = if matches!(self.g.blocks[i].kind, "row" | "fluid") {
                    1.
                } else {
                    0.15
                };
                pos[i].depth = gap + next.iter().map(|&j| pos[j].depth).fold(0., f64::max);
                if !next.is_empty() {
                    pos[i].y = next.iter().map(|&j| pos[j].y).sum::<f64>() / next.len() as f64;
                }
            }
            for &j in &self.parents[i] {
                remaining[j] -= 1;
                if remaining[j] == 0 {
                    queue.push_back(j);
                }
            }
        }
        pos
    }
}
