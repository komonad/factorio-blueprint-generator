//! Combine independent recovery banks. A buffered re-stacking face converts
//! variable-height stacks and unequal lane draw to two full-height lanes.

use super::junction::{east, rise, span, spread, SPLITTER};
use super::production::Network;
use crate::{
    board::*,
    catalog::{data, Map},
    plan::Answer,
};
use serde_json::json;

pub(super) const TOP: i32 = 8;
pub(super) const PITCH: i32 = 5;

pub(super) struct Channels<'a> {
    tracks: Vec<(i32, &'a str, usize, bool)>,
    groups: Vec<(&'a str, usize, usize, i32)>,
    pub height: i32,
}

impl<'a> Channels<'a> {
    pub fn new(inputs: &'a [String], net: &Network<'_>) -> Answer<Self> {
        let mut index = Map::<Vec<usize>>::new();
        for (i, k) in inputs.iter().enumerate() {
            index.entry(k.clone()).or_default().push(i);
        }
        let mut tracks = Vec::new();
        let mut groups = Vec::new();
        let mut row = 0;
        let mut order = index.into_values().collect::<Vec<_>>();
        order.sort_by_key(|ids| ids[0]);
        for ids in order {
            let k = inputs[ids[0]].as_str();
            if ids.windows(2).any(|w| w[1] != w[0] + 1) {
                return Err(format!("同一物料需要连续的工厂进料口 · {k}"));
            }
            let stacked = net.direct.iter().any(|direct| direct == k);
            let lane = data().belt_rate(k) / 2.;
            let n = if stacked && net.factory.inputs_s[k] < lane {
                1
            } else {
                2 * ids.len()
            };
            groups.push((k, ids[0], ids.len(), TOP + row));
            for i in 0..n {
                tracks.push((TOP + row, k, i, stacked));
                row += if stacked { 2 } else { 3 };
                if stacked && tracks.len() % 4 == 0 {
                    row += 1;
                }
            }
        }
        Ok(Self {
            tracks,
            groups,
            height: row,
        })
    }
}

/// A line carrying at most one lane of full stacks accepts side loads.
/// The first incoming belt rounds the corner and preserves its lane.
fn side_load(b: &mut Board, end: i32, y: i32, k: &str, points: &[P]) -> Answer<()> {
    if let Some(start) = points.first() {
        for &p in points {
            rise(b, p - P(0, 1), y + 1, k)?;
        }
        east(b, y, start.0, end, k)?;
    }
    Ok(())
}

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
    lanes: &Channels<'_>,
    mut supply: Map<Vec<P>>,
) -> Answer<i32> {
    let mut gather = Vec::new();
    let mut fan = Vec::new();
    let mut depth = 1;
    let mut bundles = Map::<Vec<Vec<P>>>::new();
    for &(k, first, count, y) in &lanes.groups {
        let pins = supply
            .remove(k)
            .ok_or_else(|| format!("分拣线与工厂进料不匹配 · {k}"))?;
        let n = lanes.tracks.iter().filter(|t| t.1 == k).count();
        let mut channels = vec![Vec::new(); n];
        for (i, p) in pins.into_iter().enumerate() {
            channels[i % n].push(p);
        }
        bundles.insert(k.into(), channels);
        depth = depth.max(2 * count as i32 - 1);
        for i in 0..(2 * count) as i32 {
            fan.push((y + i, TOP + PITCH * (first as i32 + i / 2) + 4 * (i % 2), k));
        }
    }
    for &(y, k, index, stacked) in lanes.tracks.iter().rev() {
        let points = &bundles[k][index];
        if points.is_empty() {
            continue;
        }
        if stacked {
            side_load(b, x, y, k, points)?;
        } else {
            combine(b, x, y, k, points)?;
        }
        let target = lanes.groups.iter().find(|g| g.0 == k).unwrap().3;
        gather.push((y, target + index as i32, k));
    }
    gather.reverse();
    let base = x + span(&gather);
    spread(b, x, base, &gather)?;
    for &(k, _, count, top) in &lanes.groups {
        let rows = 2 * count as i32;
        mix(b, base, top, rows, rows - 1, k)?;
        for row in top..top + rows {
            east(b, row, base + rows - 1, base + depth, k)?;
        }
    }
    let edge = base + depth;
    let entry = edge + span(&fan);
    spread(b, edge, entry, &fan)?;
    let rate = crate::inserters::throughput(STACK, "feed-running-single")
        .min(crate::inserters::throughput(STACK, "extract"));
    if rate <= 0. {
        return Err("回收分拣需要堆叠机械臂".into());
    }
    let mut end = entry;
    for (i, k) in inputs.iter().enumerate() {
        let head = P(entry, TOP + PITCH * i as i32 + 2);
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
        east(b, TOP + PITCH * i as i32 + 2, entry, end + 4, k)?
    }
    Ok(end + 4)
}
