//! Each side of a splitter either faces a terminal or exchanges one belt with
//! its neighbor. These connections form a path, even when belt flow reverses
//! along that path. Two sweeps therefore determine every branch's supply and
//! receiving capacity without simulating individual items.
use super::super::key;
use super::{json, Network, Value, EPS, LANE};

const SIDES: [&str; 2] = ["left", "right"];
const FIELDS: [&str; 2] = ["input_priority", "output_priority"];
type Choice = [Option<usize>; 2];

#[derive(Clone, Copy, PartialEq)]
enum Link {
    Input,
    Output,
    End,
}

struct Junction {
    links: [Link; 2],
    fresh: [bool; 2],
    volume: [f64; 2],
}

// The peer draws at most its capacity. If both belts compete for this lane,
// a fair splitter gives the peer half of the available flow.
fn share(priority: Option<usize>, side: usize, total: f64, peer: f64) -> f64 {
    let quota = match priority {
        Some(p) if p == side => 0.,
        Some(_) => total,
        None => total * 0.5,
    };
    LANE.min(total - peer.min(quota))
}

impl Junction {
    fn new(net: &Network, i: usize, demand: &[f64]) -> Self {
        let x = net.columns[i];
        let links = [net.col(i), net.col(i + 2)].map(|v| {
            if v > x {
                Link::Output
            } else if v > 0 {
                Link::Input
            } else {
                Link::End
            }
        });
        let fresh = [0, 1].map(|j| links[j] != Link::Input && net.active(i + j));
        let volume = [
            demand[i] - net.transfer(i),
            demand[i + 1] + net.transfer(i + 2),
        ];
        Self {
            links,
            fresh,
            volume,
        }
    }

    fn incoming(&self, j: usize, message: f64) -> f64 {
        if self.links[j] == Link::Input {
            message
        } else if self.fresh[j] {
            LANE
        } else {
            0.
        }
    }

    fn accepts(&self, j: usize, message: f64, need: f64) -> f64 {
        if self.links[j] == Link::Output {
            message
        } else {
            need.min(LANE)
        }
    }

    /// An outgoing edge advertises the supply that can reach its consumer.
    /// An incoming edge advertises the capacity available to its supplier.
    fn send(&self, side: usize, message: f64, need: [f64; 2], choice: Choice) -> f64 {
        let peer = 1 - side;
        let source = self.incoming(peer, message);
        let sink = self.accepts(peer, message, need[peer]);
        match self.links[side] {
            Link::Output => share(choice[1], side, source + self.incoming(side, 0.), sink),
            Link::Input => share(choice[0], side, sink + need[side].min(LANE), source),
            Link::End => 0.,
        }
    }

    fn merge(&self) -> bool {
        (0..2).all(|j| self.fresh[j] || self.links[j] == Link::Input)
    }

    fn fork(&self) -> Option<usize> {
        (self.links == [Link::Output; 2] && (self.volume[0] - self.volume[1]).abs() > EPS)
            .then(|| usize::from(self.volume[1] > self.volume[0]))
    }

    // Intermittent pickups can stall other rows behind a full outlet. On
    // equally feasible paths prefer the busier branch of a fork and avoid
    // giving a single terminal priority over a shared downstream belt.
    fn contested(&self, output: Option<usize>) -> f64 {
        if let Some(direction) = self.fork() {
            let delta = (self.volume[0] - self.volume[1]).abs();
            return match output {
                None => delta / 2.,
                Some(side) if side == direction => 0.,
                Some(_) => delta,
            };
        }
        if let Some(side) = output {
            if self.links[side] != Link::Output && self.links[1 - side] == Link::Output {
                return self.volume[1 - side] / 2.;
            }
        }
        0.
    }
}

struct Path<'a> {
    nodes: Vec<Junction>,
    demand: &'a [f64],
    left: Vec<f64>,
    remaining: Vec<f64>,
    covered: Vec<f64>,
}

impl<'a> Path<'a> {
    fn new(net: &Network, start: usize, len: usize, demand: &'a [f64]) -> Self {
        Self {
            nodes: (start..start + len)
                .map(|i| Junction::new(net, i, demand))
                .collect(),
            demand: &demand[start..=start + len],
            left: vec![0.; len],
            remaining: vec![0.; len + 1],
            covered: Vec::new(),
        }
    }

    fn lane(&mut self, choices: &[Choice]) {
        let mut message = 0.;
        for (i, node) in self.nodes.iter().enumerate() {
            self.left[i] = message;
            let need = [self.remaining[i], self.remaining[i + 1]];
            message = node.send(1, message, need, choices[i]);
        }
        message = 0.;
        for (i, node) in self.nodes.iter().enumerate().rev() {
            let need = [self.remaining[i], self.remaining[i + 1]];
            let left = self.left[i];
            let total = node.incoming(0, left) + node.incoming(1, message);
            let accepts = [
                node.accepts(0, left, need[0]),
                node.accepts(1, message, need[1]),
            ];
            for j in 0..2 {
                if node.links[j] != Link::Output {
                    let available = share(choices[i][1], j, total, accepts[1 - j]);
                    self.remaining[i + j] -= accepts[j].min(available);
                }
            }
            message = node.send(0, message, need, choices[i]);
        }
    }

    fn score(&mut self, choices: &[Choice]) -> (i64, i64, usize) {
        // A pickup prefers the near lane. The far lane can supply the rest
        // but cannot donate unused capacity to another belt's near lane.
        self.remaining.copy_from_slice(self.demand);
        self.lane(choices);
        self.lane(choices);
        let deficit = self.remaining.iter().sum::<f64>();
        let congestion = self
            .nodes
            .iter()
            .zip(choices)
            .map(|(n, c)| n.contested(c[1]))
            .sum();
        let flags = choices.iter().flatten().filter(|c| c.is_some()).count();
        (key(deficit), key(congestion), flags)
    }

    fn descend(&mut self, policy: &mut [Choice], reverse: bool) -> (i64, i64, usize) {
        let mut score = self.score(policy);
        // A bounded number of sweeps keeps the total search quadratic.
        for _ in 0..6 {
            let before = score;
            let n = policy.len() * 2;
            for k in 0..n {
                let index = if reverse { n - 1 - k } else { k };
                let (i, field) = (index / 2, index % 2);
                if field == 0 && !self.nodes[i].merge() {
                    continue;
                }
                let mut selected = policy[i][field];
                for action in [None, Some(0), Some(1)] {
                    if action == selected {
                        continue;
                    }
                    policy[i][field] = action;
                    let trial = self.score(policy);
                    if trial < score {
                        score = trial;
                        selected = action;
                    }
                }
                policy[i][field] = selected;
            }
            if score == before {
                break;
            }
        }
        score
    }

    // Across each cut the demand on one side can use all of its local
    // sources. Any excess has to cross from the other side. When that
    // side contributes a fresh belt, a fair split under contention can
    // divert half of it to the next junction. Protect a direct terminal
    // that needs more, subject to both lanes of every peer remaining fed.
    fn protect(&mut self, net: &Network, start: usize, policy: &mut [Choice]) {
        let balance = |i: usize, q: f64| {
            if net.active(start + i) {
                q - 2. * LANE
            } else {
                q
            }
        };
        let mut right = self
            .demand
            .iter()
            .enumerate()
            .map(|(i, &q)| balance(i, q))
            .sum::<f64>();
        let mut left = 0.;
        for i in 0..self.nodes.len() {
            let delta = balance(i, self.demand[i]);
            left += delta;
            right -= delta;
            if policy[i][1].is_some() {
                continue;
            }
            let node = &self.nodes[i];
            let side = match node.links {
                [Link::Input, Link::Output] if node.fresh[1] && left > LANE + EPS => 0,
                [Link::Output, Link::Input] if node.fresh[0] && right > LANE + EPS => 1,
                _ => continue,
            };
            policy[i][1] = Some(side);
            if self.score(policy).0 > 0 {
                policy[i][1] = None;
            }
        }
    }

    // Reserve each lane's preferred pickups, then let the other lane cover
    // their shortfall. A final sweep redistributes any capacity they released.
    fn draw_deficit(&mut self, policy: &[Choice], sides: &[Option<bool>], undecided: f64) -> i64 {
        let mut worst = 0;
        for first in [false, true] {
            let share = |i: usize| match sides[i] {
                Some(side) if side == first => self.demand[i],
                Some(_) => 0.,
                None => self.demand[i] * undecided,
            };
            for (i, v) in self.remaining.iter_mut().enumerate() {
                *v = share(i);
            }
            self.lane(policy);
            for (i, v) in self.remaining.iter_mut().enumerate() {
                *v += self.demand[i] - share(i);
            }
            self.covered.clone_from(&self.remaining);
            self.lane(policy);
            for (i, v) in self.remaining.iter_mut().enumerate() {
                let paid = self.covered[i] - *v;
                *v = self.demand[i] - paid;
            }
            self.lane(policy);
            worst = worst.max(key(self.remaining.iter().sum()));
        }
        worst
    }

    fn mixed_deficit(&mut self, policy: &[Choice], sides: &[Option<bool>]) -> i64 {
        self.draw_deficit(policy, sides, 0.)
    }

    // A side-loaded stream has no unique near lane. Use an even draw as
    // its central estimate, with a one-sided burst as a stress case.
    fn mixed_pressure(&mut self, policy: &[Choice], sides: &[Option<bool>]) -> (i64, i64, i64) {
        let nominal = self.score(policy).0;
        let even = self.draw_deficit(policy, sides, 0.5);
        let skew = self.mixed_deficit(policy, sides);
        (nominal, even.max(skew), even)
    }

    fn balance_merges(&mut self, policy: &mut [Choice], sides: &[Option<bool>]) {
        let initial = self.mixed_pressure(policy, sides);
        if initial.0 != 0 || initial.2 == 0 {
            return;
        }
        // Measure every confluence against the same operating point. Keep
        // independent gains together only if the combined allocation holds.
        let mut joint = policy.to_vec();
        let mut best = initial;
        let mut single = None;
        for i in 0..policy.len() {
            if !self.nodes[i].merge() {
                continue;
            }
            let old = policy[i][0];
            let mut local = initial;
            for side in [None, Some(0), Some(1)] {
                if side == old {
                    continue;
                }
                policy[i][0] = side;
                let cost = self.mixed_pressure(policy, sides);
                if cost < local {
                    local = cost;
                    joint[i][0] = side;
                }
                if cost < best {
                    best = cost;
                    single = Some((i, side));
                }
            }
            policy[i][0] = old;
        }
        if let Some((i, side)) = single {
            if self.mixed_pressure(&joint, sides) <= best {
                policy.copy_from_slice(&joint);
            } else {
                policy[i][0] = side;
            }
        }
    }

    // When two opposed lanes compete, keep the viable common-side
    // allocation as a second estimate of demand during transient bursts.
    // A priority change has to lower the worse of the two shortfalls.
    fn pressure(&mut self, policy: &[Choice], sides: &[Option<bool>]) -> i64 {
        self.mixed_deficit(policy, sides).max(self.score(policy).0)
    }

    fn balance_sides(&mut self, policy: &mut [Choice], sides: &[Option<bool>]) {
        if sides.contains(&None) {
            if sides.iter().any(Option::is_some) {
                self.balance_merges(policy, sides);
            }
            return;
        }
        if !sides.contains(&Some(false)) || !sides.contains(&Some(true)) {
            return;
        }
        let initial = self.mixed_deficit(policy, sides);
        if initial == 0 || self.score(policy).0 != 0 {
            return;
        }
        let mut work = policy.to_vec();
        let mut deficit = initial;
        // A pair drawing more than one lane on the same side can leave
        // the heavier outlet waiting even though total throughput fits.
        for i in 0..work.len() {
            let (a, b) = (self.demand[i], self.demand[i + 1]);
            if work[i][1].is_some()
                || self.nodes[i].links != [Link::Input; 2]
                || sides[i] != sides[i + 1]
                || a + b <= LANE + EPS
                || (a - b).abs() <= EPS
            {
                continue;
            }
            work[i][1] = Some(usize::from(b > a));
            let cost = self.pressure(&work, sides);
            if cost > deficit {
                work[i][1] = None;
            } else {
                deficit = cost;
            }
        }
        // First reinforce one shared outlet. Then consider releasing an
        // upstream fork that still starves consumers of the opposite lane.
        // Each pass evaluates at most two alternatives per junction.
        for release in [false, true] {
            let mut best = None;
            for i in 0..work.len() {
                let prev = work[i][1];
                if prev.is_some() != release || release && self.nodes[i].links != [Link::Output; 2]
                {
                    continue;
                }
                for side in 0..if release { 1 } else { 2 } {
                    if self.nodes[i].links[side] != Link::Output {
                        continue;
                    }
                    let next = (!release).then_some(side);
                    work[i][1] = next;
                    let cost = self.pressure(&work, sides);
                    if cost < deficit {
                        deficit = cost;
                        best = Some((i, next));
                    }
                    work[i][1] = prev;
                }
            }
            if let Some((i, output)) = best {
                work[i][1] = output;
            }
        }
        if deficit < initial {
            policy.copy_from_slice(&work);
        }
    }

    fn solve(&mut self, initial: &[Choice]) -> Option<Vec<Choice>> {
        let original = self.score(initial);
        if original.0 == 0 {
            return None;
        }
        // The effect of a merge depends on both upstream forks. Start with
        // each possible merge preference and sweep both directions.
        let mut seeds = vec![initial.to_vec()];
        for merge in [None, Some(0), Some(1)] {
            let mut seed = initial.to_vec();
            for (node, choice) in self.nodes.iter().zip(&mut seed) {
                if node.merge() {
                    choice[0] = merge;
                }
                if let Some(side) = node.fork() {
                    choice[1] = Some(side);
                }
            }
            if !seeds.contains(&seed) {
                seeds.push(seed);
            }
        }
        let mut best = original;
        let mut winner = None;
        for seed in seeds {
            for reverse in [false, true] {
                let mut policy = seed.clone();
                let score = self.descend(&mut policy, reverse);
                if score.0 < original.0 && score < best {
                    best = score;
                    winner = Some(policy);
                }
            }
        }
        winner
    }
}

fn choices(opts: &[Value]) -> Vec<Choice> {
    opts.iter()
        .map(|v| FIELDS.map(|f| SIDES.iter().position(|&s| v[f] == s)))
        .collect()
}

pub(super) fn improve(
    net: &Network,
    start: usize,
    chain: &[i32],
    demand: &[f64],
    sides: &[Option<bool>],
    settings: &mut [Value],
) {
    // A convergence from two other splitters falls outside a chain of taps
    // that receives one fresh belt at each junction.
    if !chain.windows(3).any(|v| v[0] < v[1] && v[1] > v[2]) {
        return;
    }
    let opts = &mut settings[start..start + chain.len()];
    let initial = choices(opts);
    let mut path = Path::new(net, start, chain.len(), demand);
    let mut solution = path.solve(&initial).unwrap_or_else(|| initial.clone());
    path.protect(net, start, &mut solution);
    if let Some(preferences) = sides.get(start..=start + chain.len()) {
        path.balance_sides(&mut solution, preferences);
    }
    if solution != initial {
        for (v, pair) in opts.iter_mut().zip(solution) {
            for (field, choice) in FIELDS.into_iter().zip(pair) {
                if let Some(side) = choice {
                    v[field] = json!(SIDES[side]);
                } else if let Some(obj) = v.as_object_mut() {
                    obj.remove(field);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(rate: f64) -> Network {
        Network {
            first: 1,
            count: 2,
            columns: vec![2, 3, 2, 3],
            flux: vec![-rate, rate / 2., -rate / 2., rate],
            spread: vec![1, 3],
        }
    }

    #[test]
    fn a_shared_merge_can_leave_a_lane_idle_on_the_other_branch() {
        let net = pair(90.);
        let mut path = Path::new(&net, 0, 4, &[90.; 5]);
        let fair = [[None; 2]; 4];
        assert_eq!(path.score(&fair).0, key(30.));
        assert_eq!(path.remaining, [0., 0., 0., 15., 15.]);
        let adjusted = path.solve(&fair).unwrap();
        assert_eq!(path.score(&adjusted), (0, 0, 1));
        assert_eq!(adjusted[2][1], Some(1));
    }

    #[test]
    fn separate_banks_can_prefer_opposite_sides_of_their_fork() {
        let mut net = pair(90.);
        net.columns.extend([0, 3, 2, 3, 2]);
        net.flux.extend([0., -90., 45., -45., 90.]);
        net.count = 4;
        net.spread.extend([6, 8]);
        let opts = super::super::fields(&net, &[90.; 10], &[], &[]);
        assert!(opts[4].is_null());
        assert_eq!(opts[2], json!({"output_priority":"right"}));
        assert_eq!(opts[6], json!({"output_priority":"left"}));
    }

    #[test]
    fn sufficient_capacity_preserves_existing_choices() {
        let net = pair(40.);
        let mut path = Path::new(&net, 0, 4, &[40.; 5]);
        let mut policy = [[None; 2]; 4];
        policy[1][0] = Some(0);
        assert_eq!(path.score(&policy).0, 0);
        assert_eq!(path.solve(&policy), None);
    }

    fn tapped_merge(demand: &[f64; 5], reverse: bool) -> Network {
        let rate = demand.iter().sum::<f64>() / 3.;
        let mut balance = 0.;
        let flux = demand[..4]
            .iter()
            .enumerate()
            .map(|(i, q)| {
                balance += if i % 2 == 0 { rate } else { 0. };
                balance -= q;
                balance
            })
            .collect();
        let mut columns = vec![1, 2, 3, 1];
        if reverse {
            columns.reverse();
        }
        Network {
            first: 1,
            count: 3,
            columns,
            flux,
            spread: vec![0, 2, 4],
        }
    }

    #[test]
    fn a_contested_residual_uses_the_full_local_supply_before_requesting_priority() {
        for reverse in [false, true] {
            for (first, contested) in [(192., false), (208., true)] {
                let mut demand = [first, 168., 108., 84., 120.];
                if reverse {
                    demand.reverse();
                }
                let net = tapped_merge(&demand, reverse);
                let opts = super::super::fields(&net, &demand, &[], &[]);
                let (i, side) = if reverse { (2, 1) } else { (1, 0) };
                let policy = choices(&opts);
                assert_eq!(policy[i][1], contested.then_some(side));
                let mut path = Path::new(&net, 0, opts.len(), &demand);
                assert_eq!(path.score(&policy).0, 0);
            }
        }
    }

    #[test]
    fn a_heavier_terminal_cannot_claim_a_lane_its_peer_needs() {
        let demand = [187., 180., 193., 43., 101.];
        let net = tapped_merge(&demand, false);
        let mut path = Path::new(&net, 0, 4, &demand);
        let mut policy = [[None; 2]; 4];
        policy[0][1] = Some(0);
        policy[2][0] = Some(1);
        assert_eq!(path.score(&policy).0, 0);
        let mut blocked = policy;
        blocked[1][1] = Some(0);
        assert!(path.score(&blocked).0 > 0);
        path.protect(&net, 0, &mut policy);
        assert!(policy[1][1].is_none());
    }

    #[test]
    fn opposing_pickups_can_open_a_shortfall_hidden_by_total_lane_supply() {
        let demand = [70., 140., 185., 185., 40.];
        let net = tapped_merge(&demand, false);
        let mut path = Path::new(&net, 0, 4, &demand);
        let fair = [[None; 2]; 4];
        assert_eq!(path.score(&fair).0, 0);
        for side in [false, true] {
            let mut preference = [Some(side); 5];
            let mut policy = fair;
            path.balance_sides(&mut policy, &preference);
            assert_eq!(policy, fair);
            preference[0] = None;
            path.balance_sides(&mut policy, &preference);
            assert_eq!(policy, fair);
            preference[0] = Some(!side);
            assert_eq!(path.mixed_deficit(&policy, &preference), key(2.5));
            path.balance_sides(&mut policy, &preference);
            assert_eq!(path.mixed_deficit(&policy, &preference), 0);
            assert_eq!(path.score(&policy).0, 0);
            assert_eq!(policy.iter().flatten().filter(|v| v.is_some()).count(), 1);
        }
    }

    #[test]
    fn mixed_takeoffs_keep_lane_capacity_at_both_confluences() {
        use super::super::super::schedule;
        for reverse in [false, true] {
            let mut q = [0.60 * LANE; 12];
            for i in [2, 7, 10, 11] {
                q[i] = 1.28 * LANE;
            }
            let mut spread = vec![1, 5, 6, 7, 11];
            if reverse {
                q.reverse();
                spread = spread.into_iter().rev().map(|i| q.len() - 1 - i).collect();
            }
            let rate = q.iter().sum::<f64>() / spread.len() as f64;
            let (columns, flux) =
                schedule(&q, |i| if spread.contains(&i) { rate } else { 0. }).unwrap();
            let net = Network {
                first: 4,
                count: spread.len(),
                columns: columns.into_iter().map(|x| x + 2).collect(),
                flux,
                spread,
            };
            let mut path = Path::new(&net, 0, net.columns.len(), &q);
            let initial = choices(&super::super::fields(&net, &q, &[], &[]));
            let sides = q.map(|rate| (rate > LANE).then_some(reverse));
            let before = path.mixed_pressure(&initial, &sides);
            assert_eq!(before.0, 0);
            assert!(before.2 > 0);
            let mut adjusted = choices(&super::super::fields(&net, &q, &[], &sides));
            assert_eq!(path.mixed_pressure(&adjusted, &sides), (0, 0, 0));
            let stable = adjusted.clone();
            path.balance_sides(&mut adjusted, &sides);
            assert_eq!(stable, adjusted);
        }
    }

    #[test]
    fn converging_paths_can_share_five_nearly_saturated_inputs() {
        use super::super::super::schedule;
        let mut mixed = [72.; 12];
        for i in [3, 9, 10, 11] {
            mixed[i] = 153.6;
        }
        for (demand, spread, first) in [
            ([99.2; 12], vec![1, 3, 7, 8, 9], 5),
            (mixed, vec![1, 4, 5, 9, 11], 3),
        ] {
            let rate = demand.iter().sum::<f64>() / spread.len() as f64;
            let (columns, flux) =
                schedule(&demand, |j| if spread.contains(&j) { rate } else { 0. }).unwrap();
            let net = Network {
                first,
                count: spread.len(),
                columns: columns.into_iter().map(|x| x + 2).collect(),
                flux,
                spread,
            };
            let raw = (0..net.columns.len())
                .map(|i| net.priority(i, &demand, &[]))
                .collect::<Vec<_>>();
            let opts = super::super::fields(&net, &demand, &[], &[]);
            let mut path = Path::new(&net, 0, net.columns.len(), &demand);
            assert!(path.score(&choices(&raw)).0 > 0);
            assert_eq!(path.score(&choices(&opts)).0, 0);
            assert_eq!(super::super::fields(&net, &demand, &[], &[]), opts);
        }
    }
}
