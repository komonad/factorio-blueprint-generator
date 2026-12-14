//! Propagate downstream port demands upstream in units of recipe runs.

use super::{data, Job, Plan, Process, EPS};

pub(crate) fn branch_margin(job: &Job, plan: &Plan, trial: usize) -> Option<f64> {
    let db = data();
    if db.heating.contains(&plan.surface)
        || job
            .constraints
            .get("minimum_input_belts")
            .is_some_and(|v| v == true)
    {
        return None;
    }
    // A multi-lane demand can require both a merge and a split if producers
    // are sized independently. Choose a common reserve for the entire chain.
    let branched = plan.processes.iter().any(|op| {
        op.inputs
            .iter()
            .any(|(k, q)| !db.is_fluid(k) && q * op.runs_s > db.belt_rate(k) / 2. + EPS)
    });
    branched.then(|| [1.12_f64, 1.10, 1.15, 1.14][trial % 4].max(1. / job.utilization))
}

/// A shared row must support all of its leaves even if a crossing places
/// the supply or one of its ingredients on an express underground belt.
pub(super) fn fork_limit(op: &Process) -> f64 {
    op.inputs
        .iter()
        .chain(&op.outputs)
        .filter(|(k, q)| !data().is_fluid(k) && **q > EPS)
        .map(|(k, q)| crate::fabric::express_lane_capacity(k) / q)
        .fold(f64::INFINITY, f64::min)
}

pub(super) fn partition(
    mut needs: Vec<f64>,
    minimum: usize,
    limit: f64,
    shared: f64,
) -> Option<Vec<f64>> {
    // Split oversized consumers into parallel sources. Keeping the remaining
    // consumers separate makes it possible to allocate each source whole.
    if needs.iter().any(|&q| q > limit + EPS) {
        let mut parts = Vec::new();
        for q in needs {
            let n = ((q / limit - EPS).ceil() as usize).max(1);
            if n > 256 - parts.len() {
                return None;
            }
            parts.extend(std::iter::repeat_n(q / n as f64, n));
        }
        return (parts.len() >= minimum).then_some(parts);
    }
    if needs.len() < minimum {
        return None;
    }
    // Splitters divide by two. Equal loads and a power-of-two fan-out let
    // every branch receive its share before any of its peers back up.
    needs.sort_by(|a, b| b.total_cmp(a));
    let mut groups = Vec::new();
    let mut leaves = needs.as_slice();
    while let Some(&q) = leaves.first() {
        let mut n = 1;
        while 2 * n <= leaves.len()
            && (leaves[2 * n - 1] - q).abs() <= EPS
            && (2 * n) as f64 * q <= shared.min(limit) + EPS
            && groups.len() + 1 + leaves.len() - 2 * n >= minimum
        {
            n *= 2;
        }
        groups.push(leaves[..n].iter().sum());
        leaves = &leaves[n..];
    }
    Some(groups)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unequal_consumers_do_not_compete_for_an_unregulated_fork() {
        let rows = partition(vec![10., 10., 10., 20., 45.], 1, 120., 90.).unwrap();
        assert_eq!(rows, [45., 20., 20., 10.]);
        let rows = partition(vec![96., 25., 25.], 2, 70., 60.).unwrap();
        assert_eq!(rows, [48., 48., 25., 25.]);
    }

    #[test]
    fn increasing_the_row_count_prevents_repeating_a_failed_partition() {
        let rows = partition(vec![12.; 8], 3, 90., 70.).unwrap();
        assert_eq!(rows, [48., 24., 24.]);
        assert!(partition(vec![12.; 8], 9, 90., 70.).is_none());
    }
}
