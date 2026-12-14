//! A station is optional until routing and the proposed beacon pads would
//! otherwise consume the last way to supply an electrical load.

use super::{Grid, Job};
use crate::board::*;
use crate::fabric::Link;
use crate::plan::Answer;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone)]
pub(crate) struct Requirement {
    /// A beacon load is required only while the corresponding pad is chosen.
    pub trigger: Option<P>,
    pub choices: Vec<P>,
}

pub(crate) struct Pads {
    pub side: i32,
    pub needs: Vec<Requirement>,
}

impl Pads {
    pub fn install(&self, b: &mut Board, job: &Job, chosen: &[P]) -> Answer<()> {
        let grid = Grid::parse(job)?;
        let mut nodes = Vec::new();
        for &p in chosen {
            grid.put(b, &mut nodes, p)?;
        }
        Ok(())
    }
}

struct Spatial<'a> {
    grid: Grid<'a>,
    width: i32,
    size: P,
    fixed: BTreeSet<P>,
    available: Vec<bool>,
    cost: Vec<usize>,
}

impl<'a> Spatial<'a> {
    fn new(
        b: &Board,
        size: P,
        job: &'a Job,
        anchors: &BTreeSet<P>,
        links: &[Link],
    ) -> Answer<Self> {
        let grid = Grid::parse(job)?;
        let mut blocked = vec![false; size.area() as usize];
        let width = size.0;
        for p in b
            .occ
            .keys()
            .chain(&b.reserved)
            .copied()
            .chain(links.iter().flat_map(|l| [l.from.next(), l.to.before()]))
        {
            if p.inside(size) {
                blocked[p.index(width)] = true;
            }
        }
        let fixed = b
            .entities
            .iter()
            .filter_map(|e| (e.name == grid.name).then_some(e.pos))
            .collect();
        let mut overlap = vec![None; blocked.len()];
        for &a in anchors {
            for p in square(a, 3) {
                overlap[p.index(width)] = Some(a);
            }
        }
        let mut available = vec![false; blocked.len()];
        let mut cost = vec![0; blocked.len()];
        for p in rect(P(1, 0), P(size.0 - 1, size.1)) {
            let mut hit = Vec::new();
            if square(p, grid.spec.size).all(|q| {
                if !q.inside(size) || q.0 == 0 || q.0 == size.0 - 1 || blocked[q.index(width)] {
                    return false;
                }
                if let Some(a) = overlap[q.index(width)] {
                    if !hit.contains(&a) {
                        hit.push(a);
                    }
                }
                true
            }) {
                available[p.index(width)] = true;
                cost[p.index(width)] = hit.len();
            }
        }
        Ok(Self {
            grid,
            width,
            size,
            fixed,
            available,
            cost,
        })
    }

    /// Stop as soon as the load is known to have enough unobstructed choices.
    fn scarce(&self, e: &Entity, min: usize) -> Option<(usize, Vec<P>)> {
        let (lo, hi) = self.grid.window(e);
        let mut choices = Vec::new();
        let mut available = 0;
        for p in rect(
            P(lo.0.max(1), lo.1.max(0)),
            P(hi.0.min(self.width - 1), hi.1.min(self.size.1)),
        ) {
            if self.fixed.contains(&p) {
                return None;
            }
            let k = p.index(self.width);
            if !self.available[k] {
                continue;
            }
            choices.push(p);
            if self.cost[k] == 0 {
                available += 1;
                if available >= min {
                    return None;
                }
            }
        }
        choices.sort_unstable();
        Some((available, choices))
    }
}

/// Preserve sites for loads whose only remaining choices cross planned beacons.
pub(crate) fn protect(
    b: &mut Board,
    size: P,
    job: &Job,
    links: &[Link],
    anchors: &BTreeSet<P>,
    threshold: usize,
) -> Answer<Vec<P>> {
    if threshold == 0 {
        return Ok(Vec::new());
    }
    let mut cells = Spatial::new(b, size, job, anchors, links)?;
    let mut near = BTreeMap::<P, Vec<usize>>::new();
    let mut loads = Vec::new();
    for (id, e) in b
        .entities
        .iter()
        .enumerate()
        .filter(|(_, e)| e.electrical())
    {
        if let Some((n, choices)) = cells.scarce(e, threshold) {
            for &p in &choices {
                near.entry(p).or_default().push(id);
            }
            loads.push((n, id, choices));
        }
    }
    loads.sort_by_key(|&(n, id, _)| (n, id));
    let mut served = vec![false; b.entities.len()];
    let mut sites = Vec::new();
    for (_, id, options) in loads {
        if served[id] {
            continue;
        }
        let base = b.entities[id].tiles().next().unwrap();
        let next = options
            .into_iter()
            .filter(|p| cells.available[p.index(size.0)])
            .min_by_key(|&p| {
                let gain = near[&p].iter().filter(|&&k| !served[k]).count();
                (
                    cells.cost[p.index(size.0)],
                    std::cmp::Reverse(gain),
                    base.distance(p),
                    p,
                )
            });
        let Some(p) = next else {
            return Err(format!("无法为 {:?} 预留供电位置", base));
        };
        sites.push(p);
        for &k in &near[&p] {
            served[k] = true;
        }
        for q in square(p, 2 * cells.grid.spec.size - 1).filter(|q| q.inside(size)) {
            cells.available[q.index(size.0)] = false;
        }
    }
    let mut installed = Vec::new();
    for &p in &sites {
        cells.grid.put(b, &mut installed, p)?;
    }
    Ok(sites)
}

/// Add only violated clauses. A fixed load needs at least one pole. A new
/// beacon can also satisfy its clause by moving to another site.
pub(crate) fn requirements(b: &Board, size: P, job: &Job, anchors: &BTreeSet<P>) -> Answer<Pads> {
    let cells = Spatial::new(b, size, job, anchors, &[])?;
    let mut seen = BTreeSet::new();
    let mut needs = Vec::new();
    let mut collect = |e: &Entity, trigger: Option<P>| -> Answer<()> {
        if let Some((_, choices)) = cells.scarce(e, 1) {
            if choices.is_empty() && trigger.is_none() {
                return Err(format!("布线占据了 {:?} 的全部供电位置", e.pos));
            }
            if seen.insert((trigger, choices.clone())) {
                needs.push(Requirement { trigger, choices });
            }
        }
        Ok(())
    };
    for e in b.entities.iter().filter(|e| e.electrical()) {
        collect(e, None)?;
    }
    for &p in anchors {
        collect(&Entity::new(BEACON, p, N, serde_json::json!({})), Some(p))?;
    }
    Ok(Pads {
        side: cells.grid.spec.size,
        needs,
    })
}

/// A station pad can be released by retiming straight underground spans.
/// Each iteration commits one additional hard load and checks the changed
/// electrical demand, including any inserters moved along a machine face.
pub(crate) fn relieve(b: &mut Board, size: P, job: &Job) -> Answer<bool> {
    let grid = Grid::parse(job)?;
    let empty = BTreeSet::new();
    let mut nodes = Vec::new();
    for _ in 0..12 {
        let sites = Spatial::new(b, size, job, &empty, &[])?;
        let loads = b
            .entities
            .iter()
            .filter(|e| e.electrical() && sites.scarce(e, 1).is_some())
            .collect::<Vec<_>>();
        if loads.is_empty() {
            return Ok(true);
        }
        let clearance = super::clearance::Clearance::new(b);
        let mut options = BTreeMap::<P, usize>::new();
        for e in loads {
            for p in grid.choices(e) {
                let possible = square(p, grid.spec.size).all(|q| {
                    q.inside(size)
                        && q.0 > 0
                        && q.0 < size.0 - 1
                        && !b.reserved.contains(&q)
                        && (!b.occ.contains_key(&q) || clearance.allows(q))
                });
                if possible {
                    *options.entry(p).or_default() += 1;
                }
            }
        }
        let best = options
            .into_iter()
            .filter_map(|(p, n)| {
                let cuts = square(p, grid.spec.size).collect::<BTreeSet<_>>();
                let cost = cuts.iter().filter(|p| b.occ.contains_key(p)).count();
                clearance
                    .conflict(&cuts)
                    .is_none()
                    .then_some((std::cmp::Reverse(n), cost, p))
            })
            .min();
        let Some((_, _, p)) = best else {
            return Ok(false);
        };
        clearance.apply(b, &square(p, grid.spec.size).collect())?;
        grid.put(b, &mut nodes, p)?;
    }
    Ok(false)
}
