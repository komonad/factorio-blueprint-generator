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

/// A blocked branch returns to the mixed stream. Only the selected output
/// of the last splitter can discharge, so the branch cannot leak into a riser.
pub(super) fn tap(b: &mut Board, p: P, k: &str, d: u8) -> Answer<P> {
    let (out, through) = if d == N {
        ("left", "right")
    } else {
        ("right", "left")
    };
    let far = p.step(d, 2);
    let edge = p + P(0, i32::from(d == S));
    b.add(
        SPLITTER,
        edge,
        E,
        json!({"output_priority":out,"filter":{"name":k,"quality":"normal","comparator":"="}}),
    )?;
    b.tag(edge, k);
    let branch = edge.step(d, 1) + P(1, 0);
    b.add(SPLITTER, branch, E, json!({"output_priority":out}))?;
    b.tag(branch, k);
    b.belt(p + P(1, 0), E)?;
    b.add(
        SPLITTER,
        edge + P(2, 0),
        E,
        json!({"output_priority":through}),
    )?;
    b.belt(p + P(3, 0), E)?;
    b.belt(far + P(2, 0), d)?;
    b.tag(far + P(2, 0), k);
    Ok(far + P(2, 0))
}

/// Traverse a column along the collection direction. A splitter port that points into this column
/// needs just as much clearance as an occupied tile.
pub(super) fn rise(b: &mut Board, from: P, top: i32, k: &str, d: u8) -> Answer<()> {
    let len = if d == N { from.1 - top } else { top - from.1 } + 1;
    track(b, from, len, k, d)
}

pub(super) fn track(b: &mut Board, from: P, len: i32, k: &str, d: u8) -> Answer<()> {
    if len <= 0 {
        return Ok(());
    }
    let route = path(b, from, len, d).ok_or_else(|| {
        format!(
            "分拣带从 {from:?} 无法穿到 {:?} · {k}",
            from.step(d, len - 1)
        )
    })?;
    draw(b, &route, k, d)
}
pub(super) fn draw(b: &mut Board, route: &[(P, P)], k: &str, d: u8) -> Answer<()> {
    for &(a, z) in route {
        if a == z {
            b.belt(a, d)?;
        } else {
            b.underground(a, z, d, 1)?;
            b.tag(z, k);
        }
        b.tag(a, k)
    }
    Ok(())
}

pub(super) fn path(b: &Board, from: P, len: i32, d: u8) -> Option<Vec<(P, P)>> {
    if len <= 0 {
        return Some(Vec::new());
    }
    let reach = BeltTier::by_layer(1).unwrap().reach();
    let mut next = vec![None; len as usize + 1];
    next[len as usize] = Some(len);
    let at = |i| from.step(d, i);
    let clear = |p: P| {
        b.get(p).is_none()
            && !b.reserved.contains(&p)
            && !(0..4).any(|side| {
                b.get(p.step(side, -1))
                    .is_some_and(|e| e.name == SPLITTER && e.d == side && side != d)
            })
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
    let mut parts = Vec::new();
    while i < len {
        let end = next[i as usize]?;
        parts.push((at(i), at(end - 1)));
        i = end;
    }
    Some(parts)
}

/// Both hands unload onto one through belt. The underground passage exposes
/// both end tiles for drops while the mixed stream crosses between them.
pub(super) fn collect(b: &mut Board, p: P, k: &str, d: u8) -> Answer<P> {
    let inlet = p.step(d ^ 2, 2);
    let outlet = p.step(d, 2);
    b.underground(inlet, outlet, d, 1)?;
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
        // Unblocked splitter outputs alternate. Prefer a transfer whose two
        // outgoing loads match, then schedule disjoint rows in the same column.
        let (edge, _) = edges
            .iter()
            .enumerate()
            .filter_map(|(idx, &(i, flow))| {
                let a = balance[i] - flow;
                let z = balance[i + 1] + flow;
                [a, z]
                    .into_iter()
                    .all(|q| (0..=n as i64).contains(&q))
                    .then_some((idx, ((a - z).abs(), ready[i].max(ready[i + 1]), i)))
            })
            .min_by_key(|&(_, key)| key)
            .ok_or("回收供料无法在传送带容量内安排分流顺序")?;
        let (i, flow) = edges.swap_remove(edge);
        let order = ready[i].max(ready[i + 1]);
        steps.push((order, i));
        ready[i] = order + 1;
        ready[i + 1] = order + 1;
        balance[i] -= flow;
        balance[i + 1] += flow;
    }
    Ok(steps)
}

// A bend occupies every row between its endpoints. Splitters depend only
// on their two rows, so unrelated branches can turn before the last split.
#[derive(Clone, Copy)]
enum Step {
    Bend(i32, i32),
    Split(i32),
}

struct Intake {
    inlet: i32,
    steps: Vec<(i32, Step)>,
    width: i32,
    distance: i32,
}

impl Intake {
    fn schedule(slots: &[i32], m: i32, start: i32, inlet: i32, splits: &[(usize, usize)]) -> Self {
        let n = slots.len() as i32;
        let lo = slots[0];
        let mut free = vec![1; (slots[slots.len() - 1] - lo + 1) as usize];
        let mut candidate = Self {
            inlet,
            steps: vec![],
            width: 1,
            distance: 0,
        };
        let mut add = |step| {
            let (a, z) = match step {
                Step::Bend(a, z) => {
                    candidate.distance += (a - z).abs();
                    (a.min(z), a.max(z))
                }
                Step::Split(a) => (a, a + 1),
            };
            let rows = &mut free[(a - lo) as usize..=(z - lo) as usize];
            let x = *rows.iter().max().unwrap();
            rows.fill(x + 1);
            candidate.steps.push((x, step));
            candidate.width = candidate.width.max(x + 1);
        };
        let arrive = |i| start + (2 * i + 1) * n / (2 * m);
        for i in 0..m {
            if arrive(i) < inlet + i {
                add(Step::Bend(inlet + i, arrive(i)));
            }
        }
        for i in (0..m).rev() {
            if arrive(i) > inlet + i {
                add(Step::Bend(inlet + i, arrive(i)));
            }
        }
        for &(_, i) in splits {
            add(Step::Split(start + i as i32));
        }
        for i in 0..n {
            if slots[i as usize] < start + i {
                add(Step::Bend(start + i, slots[i as usize]));
            }
        }
        for i in (0..n).rev() {
            if slots[i as usize] > start + i {
                add(Step::Bend(start + i, slots[i as usize]));
            }
        }
        candidate
    }

    fn best(slots: &[i32], m: i32) -> Answer<Self> {
        let n = slots.len() as i32;
        if m < 1 || m > n || slots.windows(2).any(|w| w[0] >= w[1]) {
            return Err("回收供料端口与生产列不匹配".into());
        }
        let mut splits = allocation(n as usize, m as usize)?;
        splits.sort_unstable();
        let mut best = None;
        let mut key = (i32::MAX, i32::MAX);
        for start in slots[0]..=slots[slots.len() - 1] + 1 - n {
            for inlet in start..=start + n - m {
                let trial = Self::schedule(slots, m, start, inlet, &splits);
                if (trial.width, trial.distance) < key {
                    key = (trial.width, trial.distance);
                    best = Some(trial);
                }
            }
        }
        best.ok_or("回收供料位置不足".into())
    }
}

pub(super) fn feed(b: &mut Board, slots: &[i32], m: i32, k: &str, amount: f64) -> Answer<i32> {
    let plan = Intake::best(slots, m)?;
    let mut active = std::collections::BTreeMap::new();
    for y in plan.inlet..plan.inlet + m {
        let p = P(0, y);
        b.port(p, k, false)?;
        b.feeder_load.insert(p, amount / f64::from(m));
        active.insert(y, 1);
    }
    for (x, step) in plan.steps {
        match step {
            Step::Bend(a, z) => {
                let begin = active.remove(&a).ok_or("弯道缺少上游物料")?;
                east(b, a, begin, x, k)?;
                let d = if z < a { N } else { S };
                for i in 0..(a - z).abs() {
                    let p = P(x, a).step(d, i);
                    b.belt(p, d)?;
                    b.tag(p, k);
                }
                east(b, z, x, x + 1, k)?;
                if active.insert(z, x + 1).is_some() {
                    return Err("转弯后供料线重叠".into());
                }
            }
            Step::Split(a) => {
                for row in a..=a + 1 {
                    if let Some(begin) = active.insert(row, x + 1) {
                        east(b, row, begin, x, k)?;
                    }
                }
                let p = P(x, a + 1);
                b.add(SPLITTER, p, E, json!({}))?;
                b.tag(p, k);
            }
        }
    }
    for &y in slots {
        east(b, y, active[&y], plan.width, k)?;
    }
    Ok(plan.width + 1)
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

#[test]
fn equal_splits_feed_each_quarter_at_full_speed() -> Answer<()> {
    for blocks in 1..=12 {
        let n = blocks * 4;
        for m in [blocks, 2 * blocks, 3 * blocks] {
            let mut rates = vec![0.; n];
            for i in 0..m {
                rates[(2 * i + 1) * n / (2 * m)] = 1.;
            }
            let mut splits = allocation(n, m)?;
            splits.sort_unstable();
            for (_, i) in splits {
                let half = (rates[i] + rates[i + 1]) / 2.;
                rates[i..=i + 1].fill(half);
            }
            assert_eq!(rates, vec![m as f64 / n as f64; n]);
        }
    }
    Ok(())
}

#[test]
fn contiguous_intakes_reach_each_spaced_draw() -> Answer<()> {
    for n in 1..=20 {
        let slots = (0..n).map(|i| 2 * i + 4 * (i / 3)).collect::<Vec<_>>();
        for m in 1..=n {
            let mut b = Board::default();
            let width = feed(&mut b, &slots, m, "scrap", f64::from(m) * 213.)?;
            assert_eq!(b.feeder_load.len(), m as usize);
            let first = *b.feeder_load.keys().min().unwrap();
            assert!((0..m).all(|i| b.feeder_load[&P(0, first.1 + i)] == 213.));
            assert_eq!(b.bounds().1 .0, width - 1);
            for &y in &slots {
                assert_eq!(b.get(P(width - 2, y)).unwrap().d, E);
            }
        }
    }
    Ok(())
}
