//! Lane envelopes for splitter chains with a fresh input at each junction.
use super::{json, Network, Value, CAPACITY, EPS};

mod pressure;

const LANE: f64 = CAPACITY / 2.;

/// Weak and strong lane supply entering a splitter. One fresh belt makes both
/// lanes available up to LANE, irrespective of the preceding terminal's draw.
#[derive(Clone, Copy)]
struct Supply(f64, f64);

impl Supply {
    /// Filling the weaker side first minimizes both the smaller residual and
    /// total carry after the single outgoing belt's per-lane limit.
    fn next(self, draw: f64) -> Self {
        let weak = (self.0 - draw.min(LANE)).min(LANE);
        let strong = (self.1 - (draw - LANE).max(0.)).min(LANE);
        Self(LANE + weak, LANE + strong)
    }

    /// While the opposite outlet requests the weak lane, alternating delivery
    /// supplies at most half that lane and at most one full strong lane.
    fn contested(self) -> f64 {
        self.0 / 2. + LANE
    }

    /// A fair terminal pair shares both lanes independently. The peer can
    /// take at most half the weak lane under contention, or its entire demand
    /// if smaller. Both outputs together must also fit the residual cut.
    fn permits(self, a: f64, b: f64) -> bool {
        a + b <= self.0 + self.1 + EPS
            && a.max(b) <= LANE + self.0 - a.min(b).min(self.0 / 2.) + EPS
    }
}

pub(super) fn fields(
    net: &Network,
    demand: &[f64],
    shared: &[bool],
    sides: &[Option<bool>],
) -> Vec<Value> {
    let mut settings: Vec<_> = net
        .columns
        .iter()
        .enumerate()
        .map(|(i, &x)| {
            if x == 0 {
                Value::Null
            } else {
                net.priority(i, demand, shared)
            }
        })
        .collect();
    let mut start = 0;
    for chain in net.columns.split(|&x| x == 0) {
        improve(net, start, chain, demand, &mut settings);
        pressure::improve(net, start, chain, demand, sides, &mut settings);
        start += chain.len() + 1;
    }
    settings
}

fn improve(net: &Network, start: usize, chain: &[i32], demand: &[f64], settings: &mut [Value]) {
    // A source split and the final two outlets leave no intermediate tap.
    if chain.len() < 3 {
        return;
    }
    let backwards = chain[0] > chain[1];
    let row = |k| {
        if backwards {
            start + chain.len() - k
        } else {
            start + k
        }
    };
    let side = if backwards { "right" } else { "left" };
    // One fresh supply per junction and monotone columns give a unique
    // order in which to propagate the remaining per-lane capacities.
    if net.active(row(0))
        || (1..=chain.len()).any(|k| !net.active(row(k)))
        || chain.windows(2).any(|w| {
            if backwards {
                w[0] <= w[1]
            } else {
                w[0] >= w[1]
            }
        })
    {
        return;
    }

    let mut supply = Supply(LANE, LANE);
    let mut upgrades = Vec::new();
    let last = chain.len() - 1;
    for k in 0..last {
        let edge = row(k).min(row(k + 1));
        let priority = &settings[edge]["output_priority"];
        if priority != side && (k == 0 || !priority.is_null()) {
            return;
        }
        let q = demand[row(k)];
        if priority.is_null() && q > supply.contested() + EPS {
            upgrades.push(edge);
        }
        supply = supply.next(q);
    }
    let (a, b) = (row(last), row(last + 1));
    if settings[a.min(b)]["output_priority"].is_null() && supply.permits(demand[a], demand[b]) {
        for i in upgrades {
            settings[i]["output_priority"] = json!(side);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::networks;
    use super::*;

    fn chain(demand: &[f64], reverse: bool) -> Network {
        networks(demand, demand.len() - 1)
            .into_iter()
            .find(|n| {
                n.first == usize::from(!reverse)
                    && n.columns
                        .windows(2)
                        .all(|w| if reverse { w[0] > w[1] } else { w[0] < w[1] })
            })
            .unwrap()
    }

    #[test]
    fn residual_lane_priority_follows_the_terminal_even_without_a_shared_port() {
        for backwards in [false, true] {
            let mut q = [194., 191., 153., 150.];
            if backwards {
                q.reverse();
            }
            let plan = chain(&q, backwards);
            let opts = fields(&plan, &q, &[], &[]);
            assert_eq!(
                opts[1]["output_priority"],
                if backwards { "right" } else { "left" }
            );
            assert_eq!(
                opts[1]["input_priority"],
                if backwards { "left" } else { "right" }
            );
            assert_eq!(opts, fields(&plan, &q, &[false; 4], &[]));
        }
    }

    #[test]
    fn successive_taps_receive_their_own_priority_on_the_board() {
        use super::super::{Board, P};
        let q = [188., 193., 193., 135., 149.];
        let plan = chain(&q, false);
        let mut board = Board::default();
        plan.place(&mut board, "iron-plate", 0, &q, &[], &[])
            .unwrap();
        for (i, &x) in plan.columns.iter().enumerate() {
            let attrs = &board.get(P(x, i as i32 + 1)).unwrap().attrs;
            if i + 1 == plan.columns.len() {
                assert!(attrs["output_priority"].is_null());
            } else {
                assert_eq!(attrs["output_priority"], "left");
            }
        }
    }

    #[test]
    fn a_zero_transfer_separates_two_oppositely_fed_chains() {
        let q = [192., 190., 149., 147., 147., 149., 190., 192.];
        let plan = networks(&q, 6)
            .into_iter()
            .find(|p| p.first == 1 && p.columns == [1, 2, 3, 0, 3, 2, 1])
            .unwrap();
        let opts = fields(&plan, &q, &[], &[]);
        assert_eq!(opts[1]["output_priority"], "left");
        assert!(opts[3].is_null());
        assert_eq!(opts[5]["output_priority"], "right");
    }

    #[test]
    fn sufficient_fair_share_or_a_second_constrained_tap_keeps_the_original_split() {
        for q in [[190., 180., 150., 150.], [190., 195., 209., 115.]] {
            let plan = chain(&q, false);
            let opts = fields(&plan, &q, &[], &[]);
            assert!(opts[1]["output_priority"].is_null());
        }
    }

    #[test]
    fn excess_on_one_lane_cannot_cross_a_single_belt() {
        let a = Supply(LANE, LANE).next(190.);
        assert_eq!(a.contested(), 180.);
        let b = a.next(195.);
        assert_eq!((b.0, b.1), (120., 215.));
        assert!(b.permits(155., 180.));
        assert!(!b.permits(156., 180.));
        assert!(!b.permits(105., 190.));
    }
}
