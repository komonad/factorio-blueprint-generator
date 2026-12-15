//! Orthogonal crossings and one-way commodity taps.

use crate::board::{BeltTier, Board, E, N, P, S};
use crate::plan::Answer;
use serde_json::json;

pub(super) const SPLITTER: &str = "turbo-splitter";

pub(super) fn east(b: &mut Board, y: i32, x: i32, end: i32, k: &str) -> Answer<()> {
    for u in x..end {
        let p = P(u, y);
        if crate::catalog::data().is_fluid(k) {
            b.pipe(p, k)?;
            continue;
        }
        b.belt(p, E)?;
        if !k.is_empty() {
            b.tag(p, k);
        }
    }
    Ok(())
}

pub(super) fn turn(b: &mut Board, x: i32, from: i32, to: i32, k: &str) -> Answer<()> {
    let d = if from > to { N } else { S };
    for i in 0..=(from - to).abs() {
        let p = P(x, from).step(d, i);
        if crate::catalog::data().is_fluid(k) {
            b.pipe(p, k)?;
            continue;
        }
        b.belt(p, if p.1 == to { E } else { d })?;
        b.tag(p, k);
    }
    Ok(())
}

/// A blocked branch returns to the mixed stream. Only the selected output
/// of the last splitter can discharge, so the branch cannot leak into a riser.
pub(super) fn tap(b: &mut Board, p: P, k: &str) -> Answer<P> {
    b.add(
        SPLITTER,
        p,
        E,
        json!({"output_priority":"left","filter":{"name":k,"quality":"normal","comparator":"="}}),
    )?;
    b.tag(p, k);
    b.add(SPLITTER, p + P(1, -1), E, json!({"output_priority":"left"}))?;
    b.tag(p + P(1, -1), k);
    b.belt(p + P(1, 0), E)?;
    b.add(SPLITTER, p + P(2, 0), E, json!({"output_priority":"right"}))?;
    b.belt(p + P(3, 0), E)?;
    b.belt(p + P(2, -2), N)?;
    b.tag(p + P(2, -2), k);
    let join = p + P(3, -3);
    b.add(SPLITTER, join, N, json!({"output_priority":"right"}))?;
    b.tag(join, k);
    Ok(join)
}

/// Traverse a column northwards. A splitter port that points into this column
/// needs just as much clearance as an occupied tile.
pub(super) fn rise(b: &mut Board, from: P, top: i32, k: &str) -> Answer<()> {
    let x = from.0;
    let len = from.1 - top + 1;
    if len <= 0 {
        return Ok(());
    }
    let reach = BeltTier::by_layer(1).unwrap().reach();
    let mut next = vec![None; len as usize + 1];
    next[len as usize] = Some(len);
    let at = |i| P(x, from.1 - i);
    let clear = |p: P| {
        b.get(p).is_none()
            && !b
                .get(p - P(1, 0))
                .is_some_and(|e| e.name == SPLITTER && e.d == E)
    };
    for i in (0..len).rev() {
        if !clear(at(i)) {
            continue;
        }
        if next[i as usize + 1].is_some() {
            next[i as usize] = Some(i + 1);
        } else {
            for z in (i + 2..=(i + reach).min(len - 1)).rev() {
                if clear(at(z)) && next[z as usize + 1].is_some() {
                    next[i as usize] = Some(z + 1);
                    break;
                }
            }
        }
    }
    let mut i = 0;
    while i < len {
        let end = next[i as usize]
            .ok_or_else(|| format!("分拣列 {x} 无法从 {} 穿到 {top} · {k}", from.1))?;
        if end == i + 1 {
            b.belt(at(i), N)?;
        } else {
            b.underground(at(i), at(end - 1), N, 1)?;
            b.tag(at(end - 1), k);
        }
        b.tag(at(i), k);
        i = end;
    }
    Ok(())
}

/// Monotone parallel tracks share a bend column when their vertical
/// intervals are disjoint. Intersecting turns preserve their track order.
fn bends(lines: &[(i32, i32, &str)]) -> Vec<Option<i32>> {
    let mut columns = vec![None; lines.len()];
    for (i, &(a, z, _)) in lines.iter().enumerate() {
        if a > z {
            columns[i] = Some(
                (0..i)
                    .filter(|&j| lines[j].0 >= z)
                    .filter_map(|j| columns[j])
                    .max()
                    .map_or(0, |c| c + 1),
            );
        }
    }
    for (i, &(a, z, _)) in lines.iter().enumerate().rev() {
        if a < z {
            columns[i] = Some(
                (i + 1..lines.len())
                    .filter(|&j| lines[j].0 <= z)
                    .filter_map(|j| columns[j])
                    .max()
                    .map_or(0, |c| c + 1),
            );
        }
    }
    columns
}

pub(super) fn span(lines: &[(i32, i32, &str)]) -> i32 {
    bends(lines)
        .into_iter()
        .flatten()
        .max()
        .map_or(0, |i| i + 1)
}

pub(super) fn spread(b: &mut Board, x: i32, end: i32, lines: &[(i32, i32, &str)]) -> Answer<()> {
    if !lines.windows(2).all(|v| v[0].0 < v[1].0 && v[0].1 < v[1].1) {
        return Err("并行供料线顺序冲突".into());
    }
    let bends = bends(lines);
    for (i, &(a, z, k)) in lines.iter().enumerate() {
        if let Some(col) = bends[i].map(|v| x + v) {
            if col >= end {
                return Err("供料转角超出过渡区".into());
            }
            east(b, a, x, col, k)?;
            turn(b, col, a, z, k)?;
            east(b, z, col + 1, end, k)?;
        } else {
            east(b, a, x, end, k)?
        }
    }
    Ok(())
}

/// Both hands unload onto one through belt. The underground passage exposes
/// both end tiles for drops while the mixed stream crosses between them.
pub(super) fn collect(b: &mut Board, p: P, k: &str) -> Answer<P> {
    let inlet = p + P(0, 2);
    let outlet = p - P(0, 2);
    b.underground(inlet, outlet, N, 1)?;
    b.tag(inlet, k);
    b.tag(outlet, k);
    for d in [N, S] {
        let at = p.step(d, 1);
        b.add(crate::board::STACK, at, d ^ 2, json!({ "use_filters":true,
            "filter_mode":"whitelist","filters":[{"index":1,"name":k,"quality":"normal","comparator":"="}]
        }))?;
        b.tag(at, k);
    }
    Ok(outlet)
}

/// A prefix of j consumers has an exact surplus equal to the difference
/// between the number of assigned sources and j times the common draw.
/// Carry only that surplus across each boundary, when both the donor and recipient have space.
fn allocation(n: usize, m: usize) -> Answer<Vec<(usize, usize)>> {
    let mut balance = vec![0i64; n];
    for i in 0..m {
        balance[(2 * i + 1) * n / (2 * m)] += n as i64;
    }
    let mut prefix = 0;
    let mut edges = Vec::new();
    for (i, q) in balance.iter().enumerate() {
        prefix += *q - m as i64;
        if prefix != 0 {
            edges.push((i, prefix));
        }
    }
    let mut ready = vec![0; n];
    let mut steps = Vec::new();
    while !edges.is_empty() {
        let prev = edges.len();
        edges.retain(|&(i, flow)| {
            let a = balance[i] - flow;
            let z = balance[i + 1] + flow;
            if ![a, z].into_iter().all(|q| (0..=n as i64).contains(&q)) {
                return true;
            }
            let order = ready[i].max(ready[i + 1]);
            steps.push((order, i));
            ready[i] = order + 1;
            ready[i + 1] = order + 1;
            balance[i] = a;
            balance[i + 1] = z;
            false
        });
        if prev == edges.len() {
            return Err("回收供料无法在传送带容量内安排分流顺序".into());
        }
    }
    Ok(steps)
}

pub(super) fn distribute(b: &mut Board, p: P, n: i32, m: i32, k: &str) -> Answer<i32> {
    if m < 1 || m > n {
        return Err("回收供料端口数与生产列不匹配".into());
    }
    let schedule = allocation(n as usize, m as usize)?;
    let layers = schedule
        .iter()
        .map(|&(t, _)| t + 1)
        .max()
        .unwrap_or_default();
    let mut active = vec![false; n as usize];
    for i in 0..m {
        active[((2 * i + 1) * n / (2 * m)) as usize] = true
    }
    for t in 0..layers {
        let mut used = vec![false; n as usize];
        for &(_, j) in schedule.iter().filter(|&&(t0, _)| t0 == t) {
            let at = p + P(t as i32, j as i32 + 1);
            b.add(SPLITTER, at, E, json!({}))?;
            b.tag(at, k);
            for i in [j, j + 1] {
                used[i] = true;
                active[i] = true;
            }
        }
        for (i, &loaded) in active.iter().enumerate() {
            if loaded && !used[i] {
                let at = p + P(t as i32, i as i32);
                b.belt(at, E)?;
                b.tag(at, k);
            }
        }
    }
    Ok(layers as i32)
}

#[test]
fn prefix_transfers_supply_uniform_draws() {
    for n in 1..=60usize {
        for m in 1..=n {
            let mut cargo = vec![0i64; n];
            let mut last = vec![None; n];
            for i in 0..m {
                cargo[(2 * i + 1) * n / (2 * m)] += n as i64;
            }
            let cuts = cargo
                .iter()
                .scan(0, |state, q| {
                    *state += q - m as i64;
                    Some(*state)
                })
                .collect::<Vec<_>>();
            let mut actions = allocation(n, m).unwrap();
            actions.sort();
            assert_eq!(actions.len(), cuts.iter().filter(|&&q| q != 0).count());
            for (t, i) in actions {
                for j in [i, i + 1] {
                    assert_ne!(last[j], Some(t));
                    last[j] = Some(t);
                }
                cargo[i] -= cuts[i];
                cargo[i + 1] += cuts[i];
                assert!([i, i + 1]
                    .into_iter()
                    .all(|j| (0..=n as i64).contains(&cargo[j])));
            }
            assert_eq!(cargo, vec![m as i64; n]);
        }
    }
}
