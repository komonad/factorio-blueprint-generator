//! Independent inlet belts constrain the rates of the machines they can reach.
//! Surplus capacity on a parallel belt cannot consume an isolated inlet.

use super::allocation::Row;
use super::{Cell, Model, EPS, P};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone)]
pub(super) struct Branch {
    pub clients: Vec<usize>,
    pub target: f64,
}

impl Branch {
    pub fn ratio(&self, m: &Model, counts: &[usize]) -> f64 {
        self.clients
            .iter()
            .map(|&j| m.speeds[m.clients[j].group][counts[j]])
            .sum::<f64>()
            / self.target
    }
}

pub(super) fn limits(m: &Model, cells: &[Cell], offsets: &[P]) -> Vec<Row> {
    let mut rows = Vec::new();
    let users = m
        .clients
        .iter()
        .enumerate()
        .map(|(i, c)| (c.pos, i))
        .collect::<BTreeMap<_, _>>();
    for (cell, &delta) in cells.iter().zip(offsets) {
        if cell.inputs.len() < 2 || !cell.services.iter().any(|s| s.centers.len() > 1) {
            continue;
        }
        let b = &cell.board;
        let mut arrivals = BTreeMap::new();
        for f in &cell.inputs {
            if f.rate > EPS && b.get(f.pin.p).is_some_and(|e| e.name.ends_with("belt")) {
                arrivals.entry(&f.name).or_insert_with(Vec::new).push(f);
            }
        }
        for inlets in arrivals.values().filter(|v| v.len() > 1) {
            let mut owners = BTreeMap::new();
            let mut merged = false;
            for (i, f) in inlets.iter().enumerate() {
                let mut p = f.pin.p;
                while let Some(e) = b.get(p).filter(|e| e.name.ends_with("belt")) {
                    if owners.insert(p, i).is_some() {
                        merged = true;
                        break;
                    }
                    if e.attrs["type"] == "input" {
                        let Some(t) = b.tunnels.iter().find(|t| t.a == p) else {
                            merged = true;
                            break;
                        };
                        p = t.b;
                    } else {
                        p = p.step(e.d, 1);
                    }
                }
            }
            if merged {
                continue;
            }
            let mut supplied = BTreeMap::new();
            for e in &b.entities {
                if !e.name.ends_with("inserter") {
                    continue;
                }
                let r = if e.name == "long-handed-inserter" {
                    2
                } else {
                    1
                };
                let Some(&k) = owners.get(&e.pos.step(e.d, r)) else {
                    continue;
                };
                let Some(recipient) = b.get(e.pos.step(e.d, -r)).filter(|e| !e.recipe.is_empty())
                else {
                    continue;
                };
                let Some(&j) = users.get(&(recipient.pos + delta)) else {
                    continue;
                };
                if supplied.insert(j, k).is_some_and(|other| other != k) {
                    merged = true;
                    break;
                }
            }
            if merged || supplied.is_empty() {
                continue;
            }
            let mut members = vec![Vec::new(); inlets.len()];
            let mut groups = BTreeSet::new();
            let mut steps = BTreeSet::new();
            for (&j, &k) in &supplied {
                let g = m.clients[j].group;
                groups.insert(g);
                steps.extend(m.groups[g].rates.iter().map(|r| r.0));
                members[k].push(j);
            }
            if steps.len() != 1
                || members.iter().any(Vec::is_empty)
                || groups
                    .iter()
                    .map(|&i| m.groups[i].positions.len())
                    .sum::<usize>()
                    != supplied.len()
                || !groups.iter().any(|&i| m.groups[i].positions.len() > 1)
            {
                continue;
            }
            let nominal = groups.iter().map(|&i| m.demand[i]).sum::<f64>();
            let total = inlets.iter().map(|f| f.rate).sum::<f64>();
            for (clients, f) in members.into_iter().zip(inlets) {
                let target = nominal * f.rate / total;
                if target <= EPS {
                    continue;
                }
                let covered = clients
                    .iter()
                    .map(|&j| m.clients[j].group)
                    .collect::<BTreeSet<_>>();
                rows.push(Row {
                    lines: vec![covered.into_iter().collect()],
                    branch: Some(Branch { clients, target }),
                });
            }
        }
    }
    rows
}
