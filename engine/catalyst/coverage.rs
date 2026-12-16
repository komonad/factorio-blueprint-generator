//! A beacon can serve more than one centrifuge. Sites exclude the full
//! ingress and egress rays so extending the box cannot sever a connection.

use super::geometry::{Bounds, Row};
use crate::board::P;

fn reaches(p: P, q: P) -> bool {
    (p.0 - q.0).abs() <= 5 && (p.1 - q.1).abs() <= 5
}

fn collide(p: P, q: P) -> bool {
    (p.0 - q.0).abs() < 3 && (p.1 - q.1).abs() < 3
}

// Each block of three by three centers is a clique in the collision graph.
// All nine grid offsets bound the number of simultaneously available sites.
fn independent_bound(sites: &[P]) -> usize {
    let mut bound = sites.len();
    for x in 0..3 {
        for y in 0..3 {
            let mut groups = 0u32;
            for p in sites {
                let bit = (p.0 + 5 + x) / 3 * 5 + (p.1 + 5 + y) / 3;
                groups |= 1 << bit;
            }
            bound = bound.min(groups.count_ones() as usize);
        }
    }
    bound
}

// One machine's entire coverage square is small enough for exact packing.
fn single(sites: &[P], count: usize, chosen: &mut Vec<P>) -> bool {
    if chosen.len() == count {
        return true;
    }
    if chosen.len() + independent_bound(sites) < count {
        return false;
    }
    for (i, &p) in sites.iter().enumerate() {
        if sites.len() - i < count - chosen.len() {
            break;
        }
        let rest = sites[i + 1..]
            .iter()
            .copied()
            .filter(|&q| !collide(p, q))
            .collect::<Vec<_>>();
        chosen.push(p);
        if single(&rest, count, chosen) {
            return true;
        }
        chosen.pop();
    }
    false
}

pub(super) fn cover(row: &Row, count: usize, reverse: bool) -> Option<(Bounds, Vec<P>)> {
    let mut bounds = row.bounds;
    let mut beacons = Vec::new();
    if count == 0 {
        return Some((bounds, beacons));
    }
    let mut sites = row.sites();
    let order = |p: P| if reverse { P(-p.0, -p.1) } else { p };
    if row.centers.len() == 1 {
        sites.sort_by_key(|&p| (bounds.add(p, 1).size().area(), order(p)));
        if !single(&sites, count, &mut beacons) {
            return None;
        }
        for &p in &beacons {
            bounds = bounds.add(p, 1);
        }
    } else {
        let mut remaining = vec![count; row.centers.len()];
        let indices = 0..row.centers.len();
        for n in indices {
            let index = if reverse {
                row.centers.len() - 1 - n
            } else {
                n
            };
            let center = row.centers[index];
            while remaining[index] > 0 {
                let p = sites
                    .iter()
                    .copied()
                    .filter(|&p| reaches(center, p))
                    .min_by_key(|&p| {
                        let gain = row
                            .centers
                            .iter()
                            .zip(&remaining)
                            .filter(|&(&q, &k)| k != 0 && reaches(p, q))
                            .count();
                        (
                            std::cmp::Reverse(gain),
                            bounds.add(p, 1).size().area(),
                            order(p),
                        )
                    })?;
                sites.retain(|&q| !collide(p, q));
                for (q, k) in row.centers.iter().zip(&mut remaining) {
                    if reaches(p, *q) {
                        *k = k.saturating_sub(1);
                    }
                }
                beacons.push(p);
                bounds = bounds.add(p, 1);
            }
        }
    }
    Some((bounds, beacons))
}
