//! Consecutive loaders may feed nonconsecutive rows inside the factory.
//! Keeping their order permits a crossing-free connection by construction.

use super::{key, schedule, Answer, Board, Network, CAPACITY, EPS, P};
use crate::board::{E, N, S};
use std::collections::BTreeMap;

fn column(first: usize, index: usize, count: usize, row: usize) -> i32 {
    match row.cmp(&(first + index)) {
        std::cmp::Ordering::Less => (index + 1) as i32,
        std::cmp::Ordering::Greater => (count - index) as i32,
        std::cmp::Ordering::Equal => 0,
    }
}

impl Network {
    pub(super) fn turn(&self, row: usize) -> i32 {
        self.spread
            .binary_search(&row)
            .map(|i| column(self.first, i, self.count, row))
            .unwrap_or(0)
    }

    pub(super) fn route_feeds(&self, b: &mut Board, item: &str, start: i32) -> Answer<()> {
        for (j, &row) in self.spread.iter().enumerate() {
            let y = start + (self.first + j) as i32;
            let to = start + row as i32;
            let x = self.turn(row);
            if x == 0 {
                continue;
            }
            for i in 1..x {
                b.belt(P(i, y), E)?;
                b.tag(P(i, y), item);
            }
            let d = if to < y { N } else { S };
            for k in 0..(to - y).abs() {
                let p = P(x, y).step(d, k);
                b.belt(p, d)?;
                b.tag(p, item);
            }
        }
        Ok(())
    }
}

// After i rows with j fresh feeds the transfer across the cut is j*rate
// minus demand in that prefix. Earlier turns no longer affect feasibility.
fn rows(demand: &[f64], count: usize, first: usize, rate: f64, limit: f64) -> Option<Vec<usize>> {
    let mut prefix = 0.;
    let mut states = BTreeMap::from([(0usize, ((0usize, 0i64), Vec::new()))]);
    for (i, &need) in demand.iter().enumerate() {
        let mut next = BTreeMap::new();
        for (&j, ((crossings, cost), path)) in &states {
            let incoming = j as f64 * rate - prefix;
            for fresh in [false, true] {
                let used = j + usize::from(fresh);
                if used > count || demand.len() - 1 - i < count - used {
                    continue;
                }
                let supply = if fresh { rate } else { 0. };
                let outgoing = incoming + supply - need;
                if outgoing.abs() > limit + EPS {
                    continue;
                }
                // At least one order of the two adjacent splitters must leave
                // between zero and one belt of material on the middle segment.
                let fits = |q: f64| (-EPS..=CAPACITY + EPS).contains(&q);
                if !fits(supply + incoming) && !fits(supply - outgoing) {
                    continue;
                }
                let mut choices = path.clone();
                let bend = if fresh {
                    choices.push(i);
                    column(first, j, count, i)
                } else {
                    0
                };
                // A zero-flow cut needs no splitter. Independent subtrees
                // cannot consume each other's supply while buffers fill.
                let candidate = (
                    (
                        *crossings + usize::from(outgoing.abs() > EPS),
                        *cost + key(f64::from(bend) + outgoing.abs() / CAPACITY),
                    ),
                    choices,
                );
                if next.get(&used).is_none_or(|prev| candidate < *prev) {
                    next.insert(used, candidate);
                }
            }
        }
        if next.is_empty() {
            return None;
        }
        states = next;
        prefix += need;
    }
    states.remove(&count).map(|(_, path)| path)
}

pub(super) fn plans(demand: &[f64], count: usize) -> Vec<Network> {
    if count == 0 || count >= demand.len() || demand.iter().any(|&q| q <= 0. || q > CAPACITY + EPS)
    {
        return Vec::new();
    }
    let rate = demand.iter().sum::<f64>() / count as f64;
    if rate > CAPACITY + EPS {
        return Vec::new();
    }
    let mut result = Vec::new();
    for first in 0..=demand.len() - count {
        // A transfer of at most one lane can fit on either side when
        // pickups alternate. Keep the full-capacity path for tighter sites.
        for limit in [CAPACITY * 0.5, CAPACITY] {
            let Some(spread) = rows(demand, count, first, rate, limit) else {
                continue;
            };
            if result
                .last()
                .is_some_and(|p: &Network| p.first == first && p.spread == spread)
            {
                continue;
            }
            let shift = spread
                .iter()
                .enumerate()
                .map(|(j, &row)| column(first, j, count, row))
                .max()
                .unwrap_or(0);
            if shift == 0 {
                continue;
            }
            let supply = |i| {
                if spread.binary_search(&i).is_ok() {
                    rate
                } else {
                    0.
                }
            };
            let Some((mut columns, flux)) = schedule(demand, supply) else {
                continue;
            };
            for x in &mut columns {
                if *x > 0 {
                    *x += shift;
                }
            }
            result.push(Network {
                first,
                count,
                columns,
                flux,
                spread,
            });
        }
    }
    result.sort_by_key(|p| {
        (
            p.splitter_count(),
            p.depth(),
            p.flux.iter().any(|q| q.abs() > CAPACITY * 0.5 + EPS),
            p.length(),
            key(p.peak(demand, true)),
        )
    });
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::LOAD;

    #[test]
    fn equal_depth_prefers_transfers_that_fit_on_one_lane() {
        let demand = [150.; 8];
        let candidates = plans(&demand, 5);
        let first = &candidates[0];
        let within_lane = |p: &Network| p.flux.iter().all(|v| v.abs() <= CAPACITY * 0.5 + EPS);
        assert!(within_lane(first));
        assert!(candidates.iter().any(|p| {
            p.depth() == first.depth()
                && p.splitter_count() == first.splitter_count()
                && p.length() < first.length()
                && !within_lane(p)
        }));
        check(first, &demand);
    }

    #[test]
    fn independent_equal_supply_groups_minimize_transfers() {
        for (count, fanout) in [(5, 2), (7, 2), (3, 3), (4, 4)] {
            let demand = vec![225. / fanout as f64; count * fanout];
            let plans = plans(&demand, count);
            let net = &plans[0];
            assert_eq!(net.splitter_count(), demand.len() - count);
            for i in 1..count {
                assert!(net.transfer(i * fanout).abs() < EPS);
            }
            check(net, &demand);
        }
    }

    fn check(net: &Network, demand: &[f64]) {
        let mut b = Board::default();
        let y = 2;
        assert!(net.fits(&b, y));
        let pins = net
            .place(&mut b, "iron-plate", y, demand, &[], &[])
            .unwrap();
        assert_eq!(pins.len(), demand.len());
        assert_eq!(b.ports.len(), net.count);
        assert!(net.peak(demand, true) <= CAPACITY + EPS);
        for (i, &q) in demand.iter().enumerate() {
            let fresh = q + net.transfer(i + 1) - net.transfer(i);
            assert_eq!(fresh > EPS, net.active(i));
            assert!((-EPS..=CAPACITY + EPS).contains(&fresh));
            let inlet = P(0, y + i as i32);
            assert_eq!(
                b.get(inlet).is_some_and(|e| e.name == LOAD),
                (net.first..net.first + net.count).contains(&i)
            );
            let pin = pins[i];
            assert_eq!(pin.p.1, inlet.1);
            assert!(b.get(pin.next()).is_none());
            assert_eq!(b.get(pin.p).unwrap().d, E);
        }
        for (j, &target) in net.spread.iter().enumerate() {
            let mut p = P(0, y + (net.first + j) as i32);
            let turn = net.turn(target);
            let dest = P(turn, y + target as i32);
            for _ in 0..p.distance(dest) {
                p = p.step(b.get(p).unwrap().d, 1);
            }
            assert_eq!(p, dest);
            assert_eq!(b.get(p).unwrap().d, E);
        }
        assert!(!net.fits(&b, y));
    }

    #[test]
    fn staggered_feeds_relieve_both_edges_of_a_contiguous_bank() {
        // Three outlets lie outside any four adjacent feeds. Two of them
        // would have to share a single edge with a 240/s capacity.
        let demand = [130.; 7];
        assert!(super::super::networks(&demand, 4).is_empty());
        let (order, plans) = super::super::ordered(&demand, 4, None).unwrap();
        assert_eq!(order, (0..7).collect::<Vec<_>>());
        assert!(!plans.is_empty());
        for plan in plans {
            check(&plan, &demand);
        }
    }

    #[test]
    fn unequal_loads_keep_all_turns_disjoint_in_both_directions() {
        let mut demand = [165., 118., 152., 130., 149., 174., 155., 136.];
        for _ in 0..2 {
            let candidates = plans(&demand, 5);
            assert!(!candidates.is_empty());
            for plan in candidates {
                check(&plan, &demand);
            }
            demand.reverse();
        }
    }

    #[test]
    fn spreading_cannot_raise_the_capacity_of_an_inlet_or_outlet() {
        assert!(plans(&[170.; 5], 3).is_empty());
        assert!(plans(&[300., 40., 50., 20.], 2).is_empty());
    }
}
