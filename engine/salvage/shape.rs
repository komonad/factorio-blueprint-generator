//! Enumerate non-dominated row and column counts for a mixed recovery floor.

use super::{overflow, production::Network, stacks};
use crate::{board::P, catalog::Rates, plan::Job, synthesis::Graph};

/// Extra columns shrink the number of rows only at quotient breakpoints.
fn counts(pairs: i32, minimum: i32) -> Vec<(i32, i32)> {
    let mut result = Vec::new();
    let mut columns = minimum;
    loop {
        let rows = (pairs - 1) / columns + 1;
        result.push((columns, rows));
        if rows == 1 {
            return result;
        }
        columns = (pairs - 1) / (rows - 1) + 1;
    }
}

pub(super) fn rank(
    job: &Job,
    net: &Network<'_>,
    g: &Graph,
    pairs: i32,
    minimum: i32,
    station: P,
) -> Vec<(i32, i32)> {
    let mut options = counts(pairs, minimum);
    let mut area = 0i64;
    let mut depth = 0;
    for block in &g.blocks {
        let P(w, h) = block.cell.size;
        area += i64::from(w) * i64::from(h);
        depth = depth.max(w);
    }
    let mut waste = Rates::new();
    for (item, amount) in &net.root.outputs {
        let draw = net.factory.inputs_s.get(item).copied().unwrap_or(0.)
            + net
                .branches
                .iter()
                .filter(|(k, _)| *k == item)
                .map(|(_, op)| op.runs_s)
                .sum::<f64>();
        let excess = amount * net.root.runs_s - draw;
        if excess > crate::plan::EPS {
            waste.insert(item.clone(), excess / pairs as f64);
        }
    }
    let tail = overflow::stacked_size(&waste, job).unwrap_or(P(0, 0));
    let (w, h) = if net.branches.is_empty() {
        (station.0 + net.direct.len() as i32 * 2 + tail.0, 0)
    } else {
        (stacks::SPLIT_END + tail.0, station.1.max(tail.1))
    };
    let pitch = station.1.max(tail.1);
    options.sort_by_key(|&(columns, rows)| {
        let x = i64::from(columns) * i64::from(w);
        let y = i64::from(rows) * i64::from(pitch.max(columns)) + i64::from(h);
        let width = x.max(i64::from(depth)).max(1);
        let height = y + (area + width - 1) / width;
        let excess = width
            .saturating_sub(i64::from(job.max_depth.unwrap_or(i32::MAX)))
            .max(0)
            + height
                .saturating_sub(i64::from(job.max_interface.unwrap_or(i32::MAX)))
                .max(0);
        // Charge the height of a tall rectangle at square frontage. A
        // narrow interface can cost more turns but carries no extra fee.
        (
            excess,
            width.max(height).saturating_mul(height),
            rows * columns,
            columns,
        )
    });
    options
}

#[test]
fn each_shape_is_minimal_in_both_dimensions() {
    for pairs in 1..120 {
        for minimum in 1..=pairs + 1 {
            let result = counts(pairs, minimum);
            let exhaustive = (minimum..=pairs.max(minimum))
                .map(|x| (x, (pairs - 1) / x + 1))
                .filter(|&(x, y)| x == minimum || (x - 1) * y < pairs)
                .collect::<Vec<_>>();
            assert_eq!(result, exhaustive);
        }
    }
}
