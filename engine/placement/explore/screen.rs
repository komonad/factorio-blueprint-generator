//! Price candidate rectangles using a short routing probe. The independent
//! beacon bound ignores competition between different machines, so passing
//! this screen still requires joint allocation on the routed layout.

use super::{prefers, Answer, Graph, Job, Placement, Plan};
use crate::board::{rect, square, BEACON, P};
use crate::catalog::data;
use crate::fabric;
use std::collections::{BTreeMap, BTreeSet};

/// All anchors within a 3x3 window overlap. Sweep in four directions and
/// retain the smallest resulting clique cover as an upper bound.
fn independent(points: &[P]) -> usize {
    let mut order = Vec::with_capacity(points.len());
    let mut bound = points.len();
    for flip in [false, true] {
        for sign in [-1, 1] {
            order.clear();
            order.extend(
                points
                    .iter()
                    .map(|&P(x, y)| if flip { (sign * y, x) } else { (sign * x, y) }),
            );
            order.sort_unstable();
            let mut total = 0;
            let mut start = 0;
            let mut band = Vec::new();
            while start < order.len() {
                band.clear();
                let stop = order[start].0 + 2;
                while start < order.len() && order[start].0 <= stop {
                    band.push(order[start].1);
                    start += 1;
                }
                band.sort_unstable();
                let mut end = i32::MIN;
                for &v in &band {
                    if v > end {
                        total += 1;
                        end = v + 2;
                    }
                }
            }
            bound = bound.min(total);
        }
    }
    bound
}

fn congestion(plan: &Plan, graph: &Graph, p: &Placement, occupied: &BTreeSet<P>) -> f64 {
    let fixed =
        p.b.entities
            .iter()
            .filter(|e| e.name == BEACON)
            .map(|e| e.pos)
            .collect::<BTreeSet<_>>();
    let mut blocked = vec![false; p.size.area() as usize];
    for &pt in p.b.occ.keys().chain(&p.b.reserved).chain(occupied) {
        if pt.inside(p.size) {
            blocked[pt.index(p.size.0)] = true;
        }
    }
    let mut score = 0.;
    for (block, &offset) in graph.blocks.iter().zip(&p.offsets) {
        if block.kind != "row" && block.kind != "fluid" {
            continue;
        }
        for service in &block.cell.services {
            let op = &plan.processes[service.step];
            if op.capacity(0) * service.centers.len() as f64 >= service.required * 1.05 {
                continue;
            }
            let side = data().machines[&op.machine].size;
            let mut speed = 0.;
            for &pos in &service.centers {
                let start = pos + offset - P(side / 2 + 4, side / 2 + 4);
                let mut available = Vec::new();
                let mut existing = 0;
                for pt in rect(start, start + P(side + 8, side + 8)) {
                    if fixed.contains(&pt) {
                        existing += 1;
                    }
                    if pt.0 >= 2
                        && pt.0 < p.size.0 - 2
                        && pt.1 >= 1
                        && pt.1 < p.size.1 - 1
                        && square(pt, 3).all(|q| !blocked[q.index(p.size.0)])
                    {
                        available.push(pt);
                    }
                }
                speed += op.capacity(existing + independent(&available));
            }
            if service.required > 0. {
                let fraction = speed / service.required;
                score += 200. * (1.05 - fraction).max(0.) + 2600. * (1. - fraction).max(0.);
            }
        }
    }
    score
}

pub(super) fn score(job: &Job, plan: &Plan, g: &Graph, p: &Placement, trial: usize) -> Answer<f64> {
    let seed = job.floor["seed"].as_u64().unwrap() as u32;
    let (occupied, hot) = fabric::preview(
        &p.b,
        p.size,
        &p.links,
        seed.wrapping_add(trial as u32),
        &BTreeMap::new(),
    )?;
    let cost = congestion(plan, g, p, &occupied);
    let height = f64::from(p.size.1);
    let width = f64::from(p.size.0 - 2);
    let area = width * height;
    let wire = p
        .links
        .iter()
        .map(|l| f64::from((l.from.p.distance(l.to.p) - 1).max(0)))
        .sum::<f64>();
    let shells =
        p.b.entities
            .iter()
            .filter(|e| e.name.ends_with("splitter"))
            .count() as f64;
    let span =
        p.b.terminals
            .values()
            .map(|ends| {
                let mut lo = p.size;
                let mut hi = P(0, 0);
                for &pt in ends {
                    lo = P(lo.0.min(pt.0), lo.1.min(pt.1));
                    hi = P(hi.0.max(pt.0), hi.1.max(pt.1));
                }
                if ends.is_empty() {
                    0.
                } else {
                    f64::from(lo.distance(hi))
                }
            })
            .sum::<f64>();
    let arms =
        p.b.entities
            .iter()
            .filter(|e| e.name.ends_with("inserter"))
            .count() as f64;
    let loss = job
        .max_interface
        .map_or(0., |h| (height - f64::from(h)).max(0.) * width)
        + job
            .max_depth
            .map_or(0., |w| (width - f64::from(w)).max(0.) * height);
    let mut rank = area
        * if prefers(job, "area") || prefers(job, "occupancy") {
            0.72
        } else {
            0.10
        };
    rank += (wire + span * 0.5 + 13. * shells)
        * if prefers(job, "belt_entities") || prefers(job, "wiring") {
            1.3
        } else {
            0.75
        };
    if prefers(job, "interface_width") {
        rank += height * 24.;
    }
    rank += arms * if prefers(job, "arms") { 12. } else { 4. };
    Ok(rank + 4. * loss + cost + 18. * hot.len() as f64)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pads_in_one_clique_cannot_be_counted_twice() {
        assert_eq!(independent(&[]), 0);
        assert_eq!(independent(&[P(1, 1), P(1, 3), P(3, 1), P(3, 3)]), 1);
        assert_eq!(independent(&[P(1, 1), P(4, 1), P(1, 4), P(4, 4)]), 4);
    }
}
