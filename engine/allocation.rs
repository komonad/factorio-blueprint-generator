//! Assign whole consumer ports to supplies before installing splitters.
//! An arbitrary fractional split needs a physical merge and flow control.

use crate::plan::EPS;
use std::cmp::Reverse;

pub(crate) fn whole(
    demands: &[f64],
    supply: &[f64],
    distance: impl Fn(usize, usize) -> i32,
) -> Option<Vec<usize>> {
    if demands.is_empty() {
        return Some(Vec::new());
    }
    if supply.is_empty() || demands.iter().sum::<f64>() > supply.iter().sum::<f64>() + EPS {
        return None;
    }
    let mut order: Vec<_> = (0..demands.len()).collect();
    order.sort_by(|&a, &b| demands[b].total_cmp(&demands[a]));
    let mut left = supply.to_vec();
    let mut chosen = vec![0; demands.len()];
    let mut branches: Vec<std::vec::IntoIter<usize>> = Vec::new();
    let mut budget = 4096 + order.len() * 2;
    let mut depth = 0;
    while depth < order.len() {
        let slot = order[depth];
        let need = demands[slot];
        if depth == branches.len() {
            let mut options: Vec<_> = (0..left.len()).filter(|&i| left[i] + EPS >= need).collect();
            options.sort_by_key(|&i| {
                (
                    (left[i] - need).abs() > EPS,
                    distance(i, slot),
                    ((left[i] - need) * 10000.).round() as i64,
                    i,
                )
            });
            // Bins with the same residual accept the same suffix. Keep the closest one.
            let mut seen = Vec::<f64>::new();
            options.retain(|&i| {
                if seen.iter().any(|&q| (q - left[i]).abs() <= EPS) {
                    return false;
                }
                seen.push(left[i]);
                true
            });
            branches.push(options.into_iter());
        }
        if let Some(i) = branches[depth].next() {
            if budget == 0 {
                return None;
            }
            budget -= 1;
            left[i] -= need;
            chosen[slot] = i;
            depth += 1;
        } else {
            if depth == 0 {
                return None;
            }
            branches.pop();
            depth -= 1;
            let prev = order[depth];
            left[chosen[prev]] += demands[prev];
        }
    }
    Some(chosen)
}

/// Keep the number of belts at its lower bound. Minimize the largest load
/// when the downstream ports can be served without splitting a port.
pub(crate) fn loads(demands: &[f64], n: usize, limit: f64) -> Option<Vec<f64>> {
    if n == 0 || demands.len() < n || demands.iter().any(|&q| q > limit + EPS) {
        return None;
    }
    let mut order = demands.to_vec();
    order.sort_by(|a, b| b.total_cmp(a));
    let mut sums = vec![0.; n];
    for v in &order {
        let index = sums
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| f64::total_cmp(a, b))?
            .0;
        sums[index] += v;
    }
    if sums.iter().any(|q| *q > limit + EPS) {
        let assignment = whole(&order, &vec![limit; n], |_, _| 0)?;
        sums.fill(0.);
        for (v, bin) in order.iter().zip(assignment) {
            sums[bin] += v;
        }
    }
    if sums.iter().any(|&q| q <= EPS) {
        return None;
    }
    sums.sort_by_key(|q| Reverse((q * 10000.).round() as i64));
    Some(sums)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_metering_required_when_whole_assignment_exists() {
        assert_eq!(loads(&[6., 6., 3.], 2, 10.), Some(vec![9., 6.]));
        assert!(whole(&[6., 6., 3.], &[7.5, 7.5], |_, _| 0).is_none());
        let assignment = whole(&[6., 6., 3.], &[9., 6.], |_, _| 0).unwrap();
        assert_eq!(assignment[2], 0);
        assert_ne!(assignment[0], assignment[1]);
    }
    #[test]
    fn backtracking_recovers_from_a_bad_greedy_choice() {
        assert_eq!(loads(&[8., 7., 6., 5., 4.], 2, 15.), Some(vec![15., 15.]));
        assert!(loads(&[9., 9., 9.], 2, 14.).is_none());
    }
    #[test]
    fn distance_breaks_ties() {
        assert_eq!(
            whole(&[2., 2.], &[2., 2.], |a, b| i32::from(a == b)),
            Some(vec![1, 0])
        );
    }
}
