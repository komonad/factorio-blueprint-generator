//! First-principles lane contract for splitter trees (task-116 audit).
//!
//! These are the *necessary* numeric conditions that the existing flow and
//! manifold code only checks partially (or not at all).  All rates are in
//! items/second, the same unit as `Flow.rate` and `Side::rate`.  A belt has
//! two lanes; `lane_capacity` is half the rated belt throughput.
//!
//! They are intentionally pure functions: they can be called from
//! `tracks::tile`, the early-depth `manifold()` builder, `flow::wire` or
//! `placement::manifold::ordered` without depending on a `Board`.

use crate::plan::EPS;

/// Rated throughput of the two lanes together.  `Side::rate` already folds
/// stack layers into this number (`belts.rs:117`): for the d44 config
/// (`belts.input.stacked = false`) a turbo belt is 60/s, so one lane is 30/s.
pub fn lane_capacity(belt_total: f64) -> f64 {
    belt_total / 2.
}

/// L1 - belt bound: the sum of all items on one belt tile must not exceed
/// the belt rating.  The generic flow path checks each item separately, so
/// an ore 60/s trunk plus a 2.16/s coal layer slips through.
pub fn belt_ok(total: f64, belt_total: f64) -> bool {
    total <= belt_total + EPS
}

/// L2 - lane bound: a stream concentrated on `lanes` lanes has capacity
/// `lanes * belt_total / 2`.  A side-loaded item is a one-lane stream.
pub fn lane_ok(total: f64, belt_total: f64, lanes: usize) -> bool {
    total <= lane_capacity(belt_total) * lanes as f64 + EPS
}

/// L3 - mixed belt: `cell/inventory.rs:139` reserves one lane per material
/// and charges a mixed belt only one lane worth of slots (`lanes = 1`).
/// At most two materials; each at most 30/s; total at most 30/s for an
/// unstacked turbo belt.  This is the repo convention, not a Factorio truth:
/// it is conservative for capacity but says nothing about *which* lane.
pub fn mixed_ok(item_rates: &[f64], belt_total: f64) -> bool {
    !item_rates.is_empty()
        && item_rates.len() <= 2
        && item_rates
            .iter()
            .all(|&q| q <= lane_capacity(belt_total) + EPS)
        && item_rates.iter().sum::<f64>() <= lane_capacity(belt_total) + EPS
}

/// L4 - a plain (unfiltered, no priority) splitter halves every input lane.
/// A complete `2^d` tree feeding equal leaves is exact only when every leaf
/// equals `total / leaves` (the 60 -> 30 -> 15 -> 7.5 ore tree at d=3).
pub fn uniform_tree_ok(total: f64, leaves: usize, demands: &[f64]) -> bool {
    leaves.is_power_of_two()
        && demands.len() == leaves
        && (demands.iter().sum::<f64>() - total).abs() <= EPS
        && demands
            .iter()
            .all(|&q| (q - total / leaves as f64).abs() <= EPS)
}

/// The rate a leaf of a balanced power-of-two tree must take so that the
/// splitter upstream never has to starve a branch.  `None` for a fan-out
/// that is not a power of two (a plain splitter cannot produce it).
pub fn splitter_leaf_rate(total: f64, leaves: usize) -> Option<f64> {
    leaves.is_power_of_two().then(|| total / leaves as f64)
}

/// L5 - merge without a splitter (`flow.rs:409` `lanes` mode).  Valid only
/// when each arm fits on one lane; the two arms then occupy one lane each.
pub fn lane_merge_ok(a: f64, b: f64, belt_total: f64) -> bool {
    a <= lane_capacity(belt_total) + EPS && b <= lane_capacity(belt_total) + EPS
}

/// L6 - priority pair (port of `manifold::lanes::Supply::permits`).  `weak`
/// and `strong` are the per-lane supplies entering a shared terminal; `a`
/// and `b` are the two terminal demands.  Without a priority field a plain
/// splitter can only give at most half the weak lane to either side.
pub fn priority_pair_ok(weak: f64, strong: f64, a: f64, b: f64, belt_total: f64) -> bool {
    // Weak/strong are the residual per-lane supplies propagated by
    // `Supply::next`; they can exceed LANE after one tap, so do not clamp.
    let lane = lane_capacity(belt_total);
    a + b <= weak + strong + EPS && a.max(b) <= lane + weak - a.min(b).min(weak / 2.) + EPS
}

/// L7 - a mixed stream may pass a plain splitter only if both lanes carry
/// the same composition.  We do not have a lane ledger, so conservative:
/// split only pure streams.  (The d44 coal side-load into an ore branch was
/// exactly this case: observed fuel per band = [6,6,1,1,0,0,6,6].)
pub fn splitter_mixed_safe(item_rates: &[f64]) -> bool {
    item_rates.len() <= 1
}

#[cfg(test)]
mod tests {
    use super::*;

    // iron-smelting max_depth44, validated 43x48 layout:
    //   processes[0].inputs = {iron-ore: 1, coal: 0.036} per run, runs_s = 60
    //   loads[0] = {machines: 104, capacity_s: 65} -> 0.625 iron-plate/s each
    //   belts.input.stacked = false -> turbo = 60/s total -> lane = 30/s
    const BELT: f64 = 60.;
    const ORE: f64 = 60.;
    const COAL: f64 = 2.16;
    const FURNACE: f64 = 0.625;

    #[test]
    fn eight_by_twelve_is_the_exact_96_furnace_partition() {
        assert_eq!(8 * 12, 96);
        assert!((96. * FURNACE - ORE).abs() < 1e-9);
        assert!((12. * FURNACE - ORE / 8.).abs() < 1e-9);
        assert_eq!(splitter_leaf_rate(ORE, 8), Some(7.5));
        assert!(uniform_tree_ok(ORE, 8, &[7.5; 8]));
        // 13 per band (104 machines) is the validated 43x48 failure shape:
        // 104 * .625 = 65/s capacity but only 60/s of ore exists -> 8 idle.
        assert!(13. * FURNACE * 8. > ORE);
        assert!((104. * FURNACE - 65.).abs() < 1e-9);
    }

    #[test]
    fn eight_by_twelve_respects_every_lane_bound() {
        let ore = ORE / 8.;
        let coal = COAL / 8.;
        assert!((ore - 7.5).abs() < 1e-9);
        assert!((coal - 0.27).abs() < 1e-9);
        assert!(lane_ok(ore, BELT, 1));
        assert!(lane_ok(ore / 2., BELT, 1));
        assert!(lane_ok(coal, BELT, 1));
        // after the ore has been split, mixing the two leaves fits both the
        // mixed-belt convention and the raw belt: 7.77 <= 30 and <= 60.
        assert!(mixed_ok(&[ore, coal], BELT));
        assert!(belt_ok(ore + coal, BELT));
        // ... but the un-split trunk is saturated and coal may NOT join it.
        assert!(belt_ok(ORE, BELT));
        assert!(!belt_ok(ORE + COAL, BELT));
        assert!(!mixed_ok(&[ORE, COAL], BELT));
    }

    #[test]
    fn plain_splitter_cannot_guarantee_a_mixed_item_reaches_all_leaves() {
        // coal is side-loaded (one lane) onto an ore branch; a plain splitter
        // has no lane ledger and must not be used to distribute it.
        assert!(splitter_mixed_safe(&[7.5]));
        assert!(!splitter_mixed_safe(&[7.5, 0.27]));
        // an unequal fan-out is not reachable with plain 50/50 splitters:
        assert!(splitter_leaf_rate(ORE, 7).is_none());
        assert!(!uniform_tree_ok(ORE, 7, &[60. / 7.; 7]));
    }

    #[test]
    fn lane_merge_and_priority_conditions_match_the_existing_codes() {
        // flow.rs:409 uses a one-lane-per-arm merge only if each half <= 30.
        assert!(lane_merge_ok(30., 30., BELT));
        assert!(!lane_merge_ok(31., 29., BELT));
        // lane_merge_ok is not sufficient by itself: two 30/s arms use both
        // lanes; a third stream has nowhere to go.
        assert!(!lane_ok(60., BELT, 1));
        // lanes.rs test `excess_on_one_lane_cannot_cross_a_single_belt`:
        // after next(190), next(195) the pair is (120,215); permits(155,180)
        // holds, (156,180) and (105,190) do not.
        assert!(priority_pair_ok(120., 215., 155., 180., 240.));
        assert!(!priority_pair_ok(120., 215., 156., 180., 240.));
        assert!(!priority_pair_ok(120., 215., 105., 190., 240.));
        // An untouched fresh pair only funds 240/s total.
        assert!(!priority_pair_ok(120., 120., 190., 180., 240.));
    }
}
