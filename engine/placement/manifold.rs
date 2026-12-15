//! A contiguous bank uses one splitter for each non-zero transfer across
//! neighboring rows. Prefix imbalance determines transfer direction and size.
//! The remaining optimization places those splitters in the fewest columns.

use super::{Answer, Board, Pin, P};
use crate::board::E;
use crate::plan::EPS;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

mod lanes;
mod spread;

const CAPACITY: f64 = 240.;

#[derive(Clone, Debug)]
pub(super) struct Network {
    first: usize,
    count: usize,
    columns: Vec<i32>,
    flux: Vec<f64>,
    // Empty for straight inputs. Otherwise each entry is the row reached by that loader.
    spread: Vec<usize>,
}

fn key(q: f64) -> i64 {
    (q * 1e8).round_ties_even() as i64
}

impl Network {
    fn col(&self, i: usize) -> i32 {
        if i == 0 {
            0
        } else {
            self.columns.get(i - 1).copied().unwrap_or(0)
        }
    }
    fn transfer(&self, i: usize) -> f64 {
        if i == 0 {
            0.
        } else {
            self.flux.get(i - 1).copied().unwrap_or(0.)
        }
    }
    pub(super) fn terminal(&self, i: usize) -> i32 {
        self.col(i).max(self.col(i + 1)).max(self.turn(i))
    }
    pub(super) fn splitter_count(&self) -> usize {
        self.columns.iter().filter(|&&x| x != 0).count()
    }
    fn length(&self) -> i32 {
        (0..=self.columns.len()).map(|i| self.terminal(i)).sum()
    }
    fn depth(&self) -> i32 {
        self.columns.iter().copied().max().unwrap_or(0)
    }
    fn active(&self, i: usize) -> bool {
        if self.spread.is_empty() {
            (self.first..self.first + self.count).contains(&i)
        } else {
            self.spread.binary_search(&i).is_ok()
        }
    }
    pub(super) fn peak(&self, demand: &[f64], between: bool) -> f64 {
        let mut peak = 0f64;
        for (i, &need) in demand.iter().enumerate() {
            let (x, y) = (self.transfer(i), self.transfer(i + 1));
            let source = need + y - x;
            peak = peak.max(source);
            if between {
                peak = peak.max(x.abs()).max(y.abs());
                let (a, b) = (self.col(i), self.col(i + 1));
                if a > 0 && b > 0 {
                    peak = peak.max(source + if a < b { x } else { -y });
                }
            }
        }
        peak
    }
    fn priority(&self, i: usize, demand: &[f64], shared: &[bool]) -> Value {
        let mut fields = json!({});
        let x = self.columns[i];
        let sides = [(i, "left", self.col(i)), (i + 1, "right", self.col(i + 2))];
        let mut fresh = Vec::new();
        let mut incoming = 0;
        for (j, side, other) in sides {
            let upstream = other > 0 && other < x;
            if self.active(j) && !upstream {
                fresh.push(side);
            }
            if self.active(j) || upstream {
                incoming += 1;
            }
        }
        if incoming == 2 && fresh.len() == 1 {
            fields["input_priority"] = json!(fresh[0]);
            // One branch consumes the residual from a priority split. When it
            // also needs more than half of the fresh belt, alternating outputs
            // can starve its last pickups while the other branch is still open.
            for (j, side, other) in sides {
                let peer = if j == i { i + 1 } else { i };
                let transfer = self.transfer(i + 1) * if j == i { -1. } else { 1. };
                if other > 0
                    && other < x
                    && self.terminal(peer) > x
                    && shared.get(j) == Some(&true)
                    && shared.get(peer) == Some(&false)
                    && transfer > CAPACITY / 2. + EPS
                {
                    // The upstream column is strictly smaller. Only compensate
                    // if its preferred outlet draws away from this terminal.
                    let upstream = if j == i { i - 1 } else { i + 1 };
                    if self.priority(upstream, demand, shared)["output_priority"] == side {
                        fields["output_priority"] = json!(side);
                    }
                }
            }
        }
        if incoming == 1 {
            for (j, side, other) in sides {
                if other >= x || demand[j] <= CAPACITY / 2. + EPS {
                    continue;
                }
                // Priority applies independently to both lanes. A serial
                // branch can starve behind a lighter direct pickup even
                // when the opposite lane of the source has spare capacity.
                let peer = if j == i { i + 1 } else { i };
                let compete = shared.get(peer) == Some(&true)
                    && shared.get(j) == Some(&false)
                    && demand[peer] > demand[j] + EPS;
                if !compete {
                    fields["output_priority"] = json!(side);
                }
            }
        }
        fields
    }
    pub(super) fn fits(&self, b: &Board, start: i32) -> bool {
        (0..=self.columns.len()).all(|i| {
            (1..=self.terminal(i) + 1).all(|x| {
                let p = P(x, start + i as i32);
                !b.occ.contains_key(&p) && !b.reserved.contains(&p)
            })
        })
    }
    pub(super) fn place(
        &self,
        b: &mut Board,
        item: &str,
        start: i32,
        demand: &[f64],
        shared: &[bool],
        sides: &[Option<bool>],
    ) -> Answer<Vec<Pin>> {
        for (j, i) in (self.first..self.first + self.count).enumerate() {
            let p = P(0, start + i as i32);
            b.port(p, item, false)?;
            let row = self.spread.get(j).copied().unwrap_or(i);
            let incoming = demand[row] + self.transfer(row + 1) - self.transfer(row);
            b.feeder_load.insert(p, incoming);
        }
        self.route_feeds(b, item, start)?;
        let fields = lanes::fields(self, demand, shared, sides);
        for ((i, &x), attrs) in self.columns.iter().enumerate().zip(fields) {
            if x == 0 {
                continue;
            }
            let p = P(x, start + i as i32 + 1);
            b.add("turbo-splitter", p, E, attrs)?;
            b.tag(p, item);
        }
        let mut pins = Vec::new();
        for i in 0..demand.len() {
            let y = start + i as i32;
            let stop = self.terminal(i);
            let first = if self.active(i) {
                self.turn(i).max(1)
            } else {
                let x = [self.col(i), self.col(i + 1)]
                    .into_iter()
                    .filter(|&x| x > 0)
                    .min()
                    .ok_or("外供支路没有分流器")?;
                if b.get(P(x - 1, y)).is_none() {
                    b.reserved.insert(P(x - 1, y));
                }
                x
            };
            for x in first..=stop {
                let p = P(x, y);
                if b.get(p).is_none() {
                    b.belt(p, E)?;
                    b.tag(p, item);
                }
            }
            pins.push(Pin::new(P(stop, y), E));
        }
        Ok(pins)
    }
}

fn schedule(demand: &[f64], supply: impl Fn(usize) -> f64) -> Option<(Vec<i32>, Vec<f64>)> {
    let n = demand.len();
    let mut net = 0.;
    let flux = demand
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            net += supply(i) - v;
            if net.abs() < EPS {
                net = 0.;
            }
            net
        })
        .collect::<Vec<_>>();
    if flux.iter().any(|v| v.abs() > CAPACITY + EPS) {
        return None;
    }
    for depth in 1..=n as i32 {
        let mut states = BTreeMap::from([(0, (0, Vec::<i32>::new()))]);
        for (i, &flow) in flux.iter().enumerate() {
            let mut next = BTreeMap::<i32, (i32, Vec<i32>)>::new();
            let range = if flow.abs() < EPS { 0..=0 } else { 1..=depth };
            for (p, (score, cols)) in &states {
                for q in range.clone() {
                    if *p != 0 && q != 0 {
                        if *p == q {
                            continue;
                        }
                        let mid = supply(i) + if *p < q { flux[i - 1] } else { -flow };
                        if !(-EPS..=CAPACITY + EPS).contains(&mid) {
                            continue;
                        }
                    }
                    let cost = score + q.max(*p);
                    let mut row = cols.clone();
                    row.push(q);
                    let candidate = (cost, row);
                    if next.get(&q).is_none_or(|old| candidate < *old) {
                        next.insert(q, candidate);
                    }
                }
            }
            states = next;
            if states.is_empty() {
                break;
            }
        }
        if let Some((_, mut columns)) = states.remove(&0) {
            columns.pop();
            return Some((columns, flux[..n - 1].to_vec()));
        }
    }
    None
}

fn patterns(demand: &[f64], count: usize) -> Vec<Network> {
    let n = demand.len();
    if count == 0 || count > n || demand.iter().any(|&q| q <= 0. || q > CAPACITY + EPS) {
        return vec![];
    }
    let rate = demand.iter().sum::<f64>() / count as f64;
    if rate > CAPACITY + EPS {
        return vec![];
    }
    let mut answer = Vec::new();
    for first in 0..=n - count {
        let supply = |i: usize| {
            if (first..first + count).contains(&i) {
                rate
            } else {
                0.
            }
        };
        if let Some((columns, flux)) = schedule(demand, supply) {
            answer.push(Network {
                first,
                count,
                columns,
                flux,
                spread: Vec::new(),
            });
        }
    }
    answer
}

type Section = (usize, Vec<i32>, Vec<f64>);

fn edge_groups(
    demand: &[f64],
    count: usize,
    skip: usize,
    other: usize,
    reverse: bool,
) -> Vec<Section> {
    if skip == 0 {
        return vec![(0, vec![], vec![])];
    }
    let mut groups = Vec::new();
    for k in 1..=count - usize::from(other > 0) {
        let width = skip + k;
        let slice = if reverse {
            &demand[demand.len() - width..]
        } else {
            &demand[..width]
        };
        for plan in patterns(slice, k) {
            if plan.first == if reverse { 0 } else { skip } {
                groups.push((width, plan.columns, plan.flux));
            }
        }
    }
    groups
}

fn networks(demand: &[f64], count: usize) -> Vec<Network> {
    let n = demand.len();
    let mut plans = patterns(demand, count);
    if count >= 2 && count < n {
        for head in 0..=n - count {
            let tail = n - count - head;
            let bottom = edge_groups(demand, count, tail, head, true);
            for (a, upper, up) in edge_groups(demand, count, head, tail, false) {
                for (z, lower, down) in &bottom {
                    if a + z > n || a.max(*z) == n {
                        continue;
                    }
                    let mut columns = upper.clone();
                    let mut flux = up.clone();
                    columns.resize(n - 1 - lower.len(), 0);
                    columns.extend(lower);
                    flux.resize(n - 1 - down.len(), 0.);
                    flux.extend(down);
                    plans.push(Network {
                        spread: Vec::new(),
                        first: head,
                        count,
                        columns,
                        flux,
                    });
                }
            }
        }
    }
    plans.sort_by_key(|p| {
        let skew = (2 * p.first + count) as i32 - n as i32;
        (
            key(p.peak(demand, false)),
            p.depth(),
            p.length(),
            skew.abs(),
            skew,
        )
    });
    plans
}

fn compact(rates: &[f64], count: usize, reserve: f64) -> Option<(Vec<usize>, Vec<Network>)> {
    let n = rates.len();
    let cap = (rates.iter().sum::<f64>() / count as f64).max(CAPACITY * (1. - reserve)) + EPS;
    let score = |p: &Network, seq: &[f64]| {
        let peak = p.peak(seq, true);
        (
            ((peak - cap).max(0.) * 1e4).round_ties_even() as i64,
            p.splitter_count(),
            p.depth(),
            p.length(),
            key(peak),
        )
    };
    let mut best = None;
    let mut seen = BTreeSet::new();
    let mut winner = None;
    'neighbors: for dist in 0..n {
        for i in 0..if dist == 0 { 1 } else { n - dist } {
            if dist > 0 && key(rates[i]) == key(rates[i + dist]) {
                continue;
            }
            let mut order = (0..n).collect::<Vec<_>>();
            order.swap(i, i + dist);
            let seq = order.iter().map(|&j| rates[j]).collect::<Vec<_>>();
            if !seen.insert(seq.iter().copied().map(key).collect::<Vec<_>>()) {
                continue;
            }
            if seen.len() > (4 * n).max(64) {
                break 'neighbors;
            }
            let mut plans = networks(&seq, count);
            if plans.is_empty() {
                continue;
            }
            plans.sort_by_key(|plan| score(plan, &seq));
            let (excess, joints, depth, length, peak) = score(&plans[0], &seq);
            let inversions = (2 * dist).saturating_sub(1);
            let cost = 5 * (12 * joints as i32 + depth + inversions as i32) + length;
            let current = (excess, cost, peak, order.clone());
            if best.as_ref().is_none_or(|old| current < *old) {
                best = Some(current);
                winner = Some((order, plans));
            }
            if excess == 0 && joints == n - count {
                break 'neighbors;
            }
        }
    }
    winner
}

// The rows outside each end of the loader interval share a single cut.
// Enumerate only subsets whose demand fits that cut.
fn possible(rates: &[f64], n: usize) -> Vec<Vec<usize>> {
    fn visit(
        rates: &[f64],
        lo: usize,
        left: usize,
        free: f64,
        seq: &mut Vec<usize>,
        answers: &mut Vec<Vec<usize>>,
    ) {
        if left == 0 {
            answers.push(seq.clone());
            return;
        }
        for i in lo..=rates.len() - left {
            if rates[i] <= free + EPS {
                seq.push(i);
                visit(rates, i + 1, left - 1, free - rates[i], seq, answers);
                seq.pop();
            }
        }
    }
    let mut sorted = rates.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mut result = Vec::new();
    if sorted.iter().take(n).sum::<f64>() <= CAPACITY + EPS {
        visit(rates, 0, n, CAPACITY, &mut Vec::new(), &mut result);
    }
    result
}

pub(super) fn ordered(
    rates: &[f64],
    count: usize,
    reserve: Option<f64>,
) -> Answer<(Vec<usize>, Vec<Network>)> {
    let n = rates.len();
    if count == 0 || count > n || rates.iter().sum::<f64>() > count as f64 * CAPACITY + EPS {
        return Err("入口带宽不足".into());
    }
    if let Some(q) = reserve {
        if !(0.0..1.0).contains(&q) {
            return Err("入口余量应在 0 到 1 之间".into());
        }
        if let Some(result) = compact(rates, count, q) {
            return Ok(result);
        }
    }
    let mut plans = networks(rates, count);
    if !plans.is_empty() {
        return Ok(((0..n).collect(), plans));
    }
    let missing = n - count;
    // Extra outlets outside the consecutive bank cross one belt on each
    // side. Distributing the incoming feeds is the only option past that cut.
    let mut light = rates.to_vec();
    light.sort_by(f64::total_cmp);
    // The number of ordered choices of labels (top, bottom, direct)
    // is bounded by choose(n,missing) * 2^missing. Avoid materializing an
    // exponential set of permutations for a long row of repeated terminals.
    let mut choices = 1u64;
    for i in 0..missing {
        choices = choices.saturating_mul((n - i) as u64) / (i + 1) as u64;
        choices = choices.saturating_mul(2);
    }
    let bytes = choices.saturating_mul(8).saturating_mul((n + 4) as u64);
    if light.iter().take(missing).sum::<f64>() > 2. * CAPACITY + EPS || bytes > 8 << 20 {
        let spread = spread::plans(rates, count);
        if spread.is_empty() {
            return Err("连续入口无法展开至各分支".into());
        }
        return Ok(((0..n).collect(), spread));
    }
    let mut candidates = Vec::new();
    for head in 0..=missing {
        let lower = possible(rates, missing - head);
        if lower.is_empty() {
            continue;
        }
        for upper in possible(rates, head) {
            for last in &lower {
                if upper.iter().any(|i| last.contains(i)) {
                    continue;
                }
                let mut order = upper.clone();
                order.extend((0..n).filter(|i| !upper.contains(i) && !last.contains(i)));
                order.extend(last);
                let inversions = order
                    .iter()
                    .enumerate()
                    .map(|(i, x)| order[i + 1..].iter().filter(|&y| y < x).count())
                    .sum::<usize>();
                candidates.push((inversions, order));
            }
        }
    }
    candidates.sort();
    let mut seen = BTreeSet::new();
    for (_, order) in candidates {
        let seq = order.iter().map(|&i| rates[i]).collect::<Vec<_>>();
        if !seen.insert(seq.iter().copied().map(key).collect::<Vec<_>>()) {
            continue;
        }
        plans = networks(&seq, count);
        if !plans.is_empty() {
            return Ok((order, plans));
        }
    }
    let plans = spread::plans(rates, count);
    if plans.is_empty() {
        Err("无法在连续入口间分配各支路流量".to_owned())
    } else {
        Ok(((0..n).collect(), plans))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn equal_draws_can_use_two_independent_splitters() {
        let demand = [120.; 4];
        let (_, plans) = ordered(&demand, 2, Some(0.)).unwrap();
        let best = &plans[0];
        assert_eq!(best.first, 1);
        assert_eq!(best.columns, vec![1, 0, 1]);
        assert_eq!(best.peak(&demand, true), 240.);
        let mut b = Board::default();
        let ports = best
            .place(&mut b, "iron-plate", 3, &demand, &[], &[])
            .unwrap();
        assert_eq!(b.ports.len(), 2);
        assert_eq!(ports.len(), 4);
    }

    #[test]
    fn a_heavier_serial_branch_can_draw_from_both_lanes() {
        for (first, columns, demand, shared, edge, priority) in [
            (
                0,
                vec![2, 1],
                [110., 205., 145.],
                [false, true, false],
                1,
                "right",
            ),
            (
                1,
                vec![1, 2],
                [145., 205., 110.],
                [false, true, false],
                0,
                "left",
            ),
        ] {
            let net = networks(&demand, 2)
                .into_iter()
                .find(|n| n.first == first && n.columns == columns)
                .unwrap();
            let mut board = Board::default();
            net.place(&mut board, "iron-plate", 0, &demand, &shared, &[])
                .unwrap();
            let splitter = board.get(P(columns[edge], edge as i32 + 1)).unwrap();
            assert_eq!(splitter.name, "turbo-splitter");
            assert!(splitter.attrs.get("output_priority").is_none());
            assert_eq!(
                net.priority(edge, &demand, &[])["output_priority"],
                priority
            );
            assert_eq!(
                net.priority(edge, &demand, &[true; 3])["output_priority"],
                priority
            );
            assert_eq!(
                net.priority(1 - edge, &demand, &shared),
                net.priority(1 - edge, &demand, &[])
            );

            let mut lighter = demand;
            lighter.swap(edge, edge + 1);
            let net = networks(&lighter, 2)
                .into_iter()
                .find(|n| n.first == first && n.columns == columns)
                .unwrap();
            assert_eq!(
                net.priority(edge, &lighter, &shared)["output_priority"],
                priority
            );
        }
    }

    #[test]
    fn serial_terminal_needing_most_of_a_fresh_belt_gets_priority() {
        for mirror in [false, true] {
            let mut demand = [142., 161., 205., 194.];
            let mut shared = [false, false, true, true];
            let mut columns = [3, 2, 1];
            if mirror {
                demand.reverse();
                shared.reverse();
                columns.reverse();
            }
            let net = networks(&demand, 3)
                .into_iter()
                .find(|n| n.first == usize::from(mirror) && n.columns == columns)
                .unwrap();
            let fields = net.priority(1, &demand, &shared);
            assert_eq!(
                fields["output_priority"],
                if mirror { "left" } else { "right" }
            );
            assert_eq!(
                fields["input_priority"],
                if mirror { "right" } else { "left" }
            );
            assert!(net.priority(1, &demand, &[])["output_priority"].is_null());
            assert!(net.priority(1, &demand, &[true; 4])["output_priority"].is_null());
            let mut unprioritized = shared;
            unprioritized[if mirror { 0 } else { 3 }] = false;
            assert!(net.priority(1, &demand, &unprioritized)["output_priority"].is_null());
            let mut balanced = net.clone();
            balanced.flux[1] = if mirror { -120. } else { 120. };
            assert!(balanced.priority(1, &demand, &shared)["output_priority"].is_null());
        }
    }

    #[test]
    fn demand_exceeding_the_source_cut_is_rejected() {
        assert!(ordered(&[170., 80.], 1, None).is_err());
    }
}
