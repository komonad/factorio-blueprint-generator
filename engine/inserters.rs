//! Inserter service curves in items per second for each contact type.
use crate::board::{LEGENDARY, STACK};
use crate::catalog::Rates;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::OnceLock;

mod commission;
pub(crate) use commission::fit;

pub(crate) fn throughput(arm: &str, mode: &str) -> f64 {
    static RATES: OnceLock<BTreeMap<&'static str, Rates>> = OnceLock::new();
    let rates = RATES.get_or_init(|| {
        let mut rows = include_str!("../fbg/resources/inserters.csv").lines();
        let keys = rows.next().unwrap().split(',').skip(2).collect::<Vec<_>>();
        rows.filter_map(|line| {
            let mut v = line.split(',');
            if v.next()? != LEGENDARY {
                return None;
            }
            let name = v.next()?;
            let table = keys
                .iter()
                .zip(v)
                .filter_map(|(k, v)| Some((k.to_string(), v.parse().ok()?)))
                .collect();
            Some((name, table))
        })
        .collect()
    });
    rates
        .get(arm)
        .and_then(|m| m.get(mode))
        .copied()
        .unwrap_or(0.)
}

/// A partial belt stack occupies a whole slot even when the next inserter
/// can drop more. Keep complete stacks on every shared discharge lane.
pub(crate) fn extract_capacity(count: usize) -> f64 {
    match count {
        0..=3 => throughput(STACK, "extract-4") * count as f64 / 4.,
        4..=7 => throughput(STACK, "extract-4"),
        8..=11 => throughput(STACK, "extract-8"),
        12..=15 => throughput(STACK, "extract-12"),
        _ => throughput(STACK, "extract"),
    }
}

pub(crate) fn discharge(rate: f64, limit: usize) -> (usize, f64) {
    let cap = limit.min(16);
    let maximal = if cap < 4 { cap } else { cap / 4 * 4 };
    let count = (4..=maximal)
        .step_by(4)
        .find(|&n| rate <= extract_capacity(n))
        .unwrap_or(maximal);
    (count, extract_capacity(count))
}

pub(crate) fn product_slots(rate: f64, limit: usize) -> Value {
    let (n, _) = discharge(rate, limit);
    if n < limit.min(16) {
        json!({"override_stack_size":n})
    } else {
        json!({})
    }
}
