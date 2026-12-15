//! Match recovery outlets to the placed consumers along the production floor.

use crate::{
    board::P,
    catalog::{data, Map},
    plan::EPS,
    synthesis::Graph,
};

pub(super) struct Origin<'a> {
    pub width: i32,
    pub exits: &'a Map<P>,
}

struct Demand {
    points: Vec<(i32, f64)>,
    count: usize,
    share: f64,
    capacity: f64,
}

impl Demand {
    fn distance(&mut self) -> i64 {
        self.points.sort_unstable_by_key(|v| v.0);
        let mut net: f64 = 0.;
        let mut cost = 0;
        for segment in self.points.windows(2) {
            net += segment[0].1;
            let n = ((net.abs() - EPS) / self.capacity).ceil() as i64;
            cost += n * i64::from(segment[1].0 - segment[0].0);
        }
        self.points.retain(|v| v.1 > 0.);
        cost
    }
}

fn sequence<F: FnMut(&[usize]) -> i64>(count: usize, mut length: F) -> Vec<usize> {
    let mut order = (0..count).collect::<Vec<_>>();
    let mut cost = length(&order);
    let mut gap = count / 2;
    while gap != 0 {
        let mut changed = false;
        for i in 0..count - gap {
            order.swap(i, i + gap);
            let next = length(&order);
            if next < cost {
                cost = next;
                changed = true;
            } else {
                order.swap(i, i + gap);
            }
        }
        if !changed {
            gap /= 2;
        }
    }
    order
}

pub(super) fn arrange(
    origins: &[Origin<'_>],
    g: &Graph,
    offsets: &[P],
    edge: i32,
    rows: i32,
) -> Vec<usize> {
    let mut demand = Map::<Demand>::new();
    for origin in origins {
        for k in origin.exits.keys() {
            demand
                .entry(k.clone())
                .or_insert_with(|| Demand {
                    count: 0,
                    share: 0.,
                    capacity: data().belt_rate(k),
                    points: vec![],
                })
                .count += 1;
        }
    }
    for &z in &g.external {
        let f = g.sink(z);
        if let Some(target) = demand.get_mut(&f.name) {
            let x = (f.pin.before() + offsets[z.owner]).0 - edge;
            target.points.push((x, f.rate));
            target.share += f.rate;
        }
    }
    for target in demand.values_mut() {
        target.share /= target.count as f64;
        // Independent shipments keep their own belt over the whole interval.
        if target.share > EPS
            && target.count == target.points.len()
            && target
                .points
                .iter()
                .all(|p| (p.1 - target.share).abs() <= EPS)
        {
            target.capacity = target.share;
        }
    }
    sequence(origins.len(), |order| {
        let mut x = 0;
        let mut cost = 0i64;
        for &i in order {
            // Each upstream row has a dedicated feed up to its turn.
            cost += i64::from(rows) * i64::from(x);
            for (k, &p) in origins[i].exits {
                let t = demand.get_mut(k).unwrap();
                t.points.push((x + p.0, -t.share));
            }
            x += origins[i].width;
        }
        cost + demand.values_mut().map(Demand::distance).sum::<i64>()
    })
}

#[test]
fn an_outlet_can_cross_several_unrelated_origins() {
    let order = sequence(6, |seq| seq.iter().position(|i| *i == 5).unwrap() as i64);
    assert_eq!(order[0], 5);
    assert_eq!(sequence(3, |_| 0), vec![0, 1, 2]);
}
