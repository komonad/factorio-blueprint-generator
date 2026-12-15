//! Estimate access around placed machines. A feasible orientation of the
//! fluid sockets is necessary. Belt routing and joint beacon coverage are
//! checked later, so their local estimates affect rank only.
use super::*;

struct Occupancy {
    origin: P,
    size: P,
    busy: Vec<bool>,
}

impl Occupancy {
    fn new(boxes: &[Body], hands: &[P]) -> Self {
        let hull = boxes.iter().copied().reduce(Body::merge).unwrap();
        let size = hull.hi - hull.lo + P(1, 1);
        let mut busy = vec![false; size.area() as usize];
        for b in boxes {
            for p in rect(b.lo, b.hi + P(1, 1)) {
                busy[(p - hull.lo).index(size.0)] = true;
            }
        }
        for &p in hands {
            busy[(p - hull.lo).index(size.0)] = true;
        }
        Self {
            origin: hull.lo,
            size,
            busy,
        }
    }
    fn free(&self, p: P) -> bool {
        let q = p - self.origin;
        !q.inside(self.size) || !self.busy[q.index(self.size.0)]
    }

    // Centers on the same modulo-three lattice never overlap. The largest
    // such subset bounds available coverage from below for this machine.
    fn beacon_gap(&self, b: Body, need: usize) -> usize {
        if need == 0 {
            return 0;
        }
        let mut residues = [0usize; 9];
        for site in rect(b.lo - P(4, 4), b.hi + P(5, 5)) {
            if square(site, 3).all(|p| self.free(p)) {
                let id = (site.0.rem_euclid(3) + 3 * site.1.rem_euclid(3)) as usize;
                residues[id] += 1;
                if residues[id] >= need {
                    return 0;
                }
            }
        }
        need - residues.into_iter().max().unwrap()
    }
}

impl Graph {
    pub(super) fn service_cost(&self, boxes: &[Body], hands: &[P]) -> Option<i32> {
        let grid = Occupancy::new(boxes, hands);
        let mut cost = 0;
        for (m, &b) in self.machines.iter().zip(boxes) {
            let center = b.center();
            let ports = if m.rotations.is_empty() {
                0
            } else {
                let options = m
                    .rotations
                    .iter()
                    .filter(|r| {
                        r.iter()
                            .all(|group| group.iter().any(|&delta| grid.free(center + delta)))
                    })
                    .count();
                if options == 0 {
                    return None;
                }
                cost += 2 * (m.rotations.len() - options) as i32;
                m.rotations[0].len()
            };
            let need = m.free + ports;
            if need > 0 {
                let mut access = 0;
                for dir in 0..4 {
                    let p = P::default().step(dir, b.face(dir) + 1);
                    for t in -b.face(dir + 3)..=b.face(dir + 1) {
                        let arm = p.step(dir + 1, t);
                        if grid.free(arm) && grid.free(arm.step(dir, 1)) {
                            access += 1;
                        }
                    }
                }
                cost += 40 * need.saturating_sub(access) as i32
                    + 3 * (need + 2).saturating_sub(access) as i32;
            }
            cost += 42 * grid.beacon_gap(b, m.towers) as i32;
        }
        Some(cost)
    }
}
