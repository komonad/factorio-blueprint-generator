//! Combine independent recovery banks. A buffered re-stacking face converts
//! variable-height stacks and unequal lane draw to two full-height lanes.

use super::junction::{east, rise, spread, SPLITTER};
use crate::{
    board::*,
    catalog::{data, Map},
    plan::Answer,
};
use serde_json::json;

pub(super) const TOP: i32 = 8;

fn combine(b: &mut Board, end: i32, y: i32, k: &str, points: &[P]) -> Answer<()> {
    let mut at = None;
    for &p in points {
        if let Some(x) = at {
            rise(b, p - P(0, 1), y + 2, k)?;
            east(b, y, x, p.0 + 1, k)?;
            east(b, y + 1, p.0, p.0 + 1, k)?;
            b.add(
                SPLITTER,
                P(p.0 + 1, y + 1),
                E,
                json!({"output_priority":"left"}),
            )?;
            b.tag(P(p.0 + 1, y + 1), k);
            at = Some(p.0 + 2);
        } else {
            rise(b, p - P(0, 1), y + 1, k)?;
            at = Some(p.0);
        }
    }
    if let Some(x) = at {
        east(b, y, x, end, k)?;
    }
    Ok(())
}

pub(super) fn mix(b: &mut Board, x: i32, y: i32, n: i32, depth: i32, k: &str) -> Answer<()> {
    for col in 0..depth {
        let mut i = 0;
        while i < n {
            if (i + col) % 2 == 0 && i + 1 < n {
                b.add(SPLITTER, P(x + col, y + i + 1), E, json!({}))?;
                b.tag(P(x + col, y + i + 1), k);
                i += 2;
            } else {
                east(b, y + i, x + col, x + col + 1, k)?;
                i += 1;
            }
        }
    }
    Ok(())
}

pub(super) fn manifold(
    b: &mut Board,
    x: i32,
    inputs: &[String],
    mut supply: Map<Vec<P>>,
) -> Answer<i32> {
    let mut groups = Map::<Vec<usize>>::new();
    for (i, k) in inputs.iter().enumerate() {
        groups.entry(k.clone()).or_default().push(i);
    }
    let mut gather = Vec::new();
    let mut fan = Vec::new();
    let span = 2 * groups.values().map(Vec::len).max().unwrap_or(1) as i32;
    let depth = 2 * groups.values().map(|v| v.len()).max().unwrap_or(0) as i32 + 1;
    let mut order = groups.into_iter().collect::<Vec<_>>();
    order.sort_by_key(|(_, ids)| std::cmp::Reverse(ids[0]));
    for (k, ids) in order {
        let pins = supply
            .remove(&k)
            .ok_or_else(|| format!("分拣线与工厂进料不匹配 · {k}"))?;
        let n = ids.len() * 2;
        let mut channels = vec![Vec::new(); n];
        for (i, p) in pins.into_iter().enumerate() {
            channels[i % n].push(p);
        }
        for (i, j) in ids.iter().copied().enumerate().rev() {
            for side in (0..2).rev() {
                combine(
                    b,
                    x,
                    TOP + 6 * j as i32 + 3 * side as i32,
                    &k,
                    &channels[2 * i + side],
                )?;
            }
        }
        if ids.windows(2).any(|w| w[1] != w[0] + 1) {
            return Err(format!("同一物料需要连续的工厂进料口 · {k}"));
        }
        let top = TOP + 6 * ids[0] as i32;
        mix(b, x + span, top, n as i32, depth, &k)?;
        for i in 0..n as i32 {
            let item = inputs[ids[0]].as_str();
            if !channels[i as usize].is_empty() {
                gather.push((top + 3 * i, top + i, item));
            }
            fan.push((top + i, top + 6 * (i / 2) + 4 * (i % 2), item));
        }
    }
    gather.sort();
    fan.sort();
    spread(b, x, x + span, &gather)?;
    let edge = x + span + depth;
    spread(b, edge, edge + span, &fan)?;
    let entry = edge + span;
    let rate = crate::inserters::throughput(STACK, "feed-running-single")
        .min(crate::inserters::throughput(STACK, "extract"));
    if rate <= 0. {
        return Err("回收分拣需要堆叠机械臂".into());
    }
    let mut end = entry;
    for (i, k) in inputs.iter().enumerate() {
        let head = P(entry, TOP + 6 * i as i32 + 2);
        let count = (data().belt_rate(k) * 0.5 / rate).ceil() as i32 + 1;
        end = end.max(entry + count);
        for d in [N, S] {
            let y = head.step(d, 2).1;
            east(b, y, entry, entry + count, k)?;
            for col in 0..count {
                let p = head.step(d, 1) + P(col, 0);
                b.add(STACK, p, d, json!({}))?;
                b.tag(p, k);
            }
        }
    }
    for (i, k) in inputs.iter().enumerate() {
        east(b, TOP + 6 * i as i32 + 2, entry, end + 4, k)?
    }
    Ok(end + 4)
}
