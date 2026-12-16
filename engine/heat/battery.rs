//! A direct fuel pickup starts the first tower at ambient temperature.
//! A continuous heated feeder carries fuel to every other tower.

use super::*;

/// A central feeder needs one belt row, one heat-pipe row and a tower
/// footprint. A side feeder leaves the aisles available for material.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Spacing {
    Free,
    Close,
    Central,
    Shared,
}

pub(crate) fn spacing(trial: usize) -> Spacing {
    match (trial / 4) % 4 {
        0 => Spacing::Free,
        2 => Spacing::Shared,
        3 => Spacing::Central,
        _ => Spacing::Close,
    }
}

pub(super) fn count(load: f64, processes: usize) -> i32 {
    let estimated = load * 1.5 + processes as f64 * 800_000.;
    (estimated / super::tower_watts()).ceil().max(1.) as i32
}

pub(super) fn planned(load: f64, processes: usize, trial: usize) -> i32 {
    let base = count(load, processes);
    if base <= 2 || spacing(trial) != Spacing::Shared {
        return base;
    }
    // Merging beacon strips shifts heat demand from the fixed cells to the
    // extra underground mouths between them. Reserve an equal routing load
    // and keep the edge ignition tower available for the trunk during startup.
    ((2. * load + processes as f64 * 800_000.) / super::tower_watts()).ceil() as i32 + 1
}

pub(super) fn can_feed(count: i32, fuel: &str) -> bool {
    let db = data();
    let t = &db.thermal;
    // The common line may receive only one unstacked lane around its first turn.
    let lane = db.belts[crate::inserters::tiers().primary().key].speed * 240.;
    count <= 2 || (count - 1) as f64 * super::tower_watts() <= lane * t.fuels[fuel] * t.effectivity
}

fn bank(count: i32, dir: u8, fuel: &str) -> Answer<Board> {
    let mut b = Board::default();
    let origin = P(3, if dir == S { 1 } else { count * 3 - 1 });
    add_tower(&mut b, origin, origin.1, fuel)?;
    let entry = origin.step(dir, 1);
    b.port(P(0, entry.1), fuel, false)?;
    for x in [3, 4] {
        b.add(HEAT, P(x, origin.step(dir, 2).1), N, json!({}))?;
    }
    for i in 1..count {
        let center = origin.step(E, 1).step(dir, 3 * i + 1);
        let arm = center.step(W, 2).step(dir, 1);
        b.add(HEAT, center.step(W, 2), N, json!({}))?;
        controlled(&mut b, center, arm, fuel)?;
    }
    let last = 3 * count - 1;
    for i in 1..=last {
        let p = P(1, origin.step(dir, i).1);
        b.belt(p, if i == last { E } else { dir })?;
        b.tag(p, fuel);
    }
    Ok(b)
}

/// Spread sources by cumulative heat load. The heated spine lies next to the
/// fuel line, with each tower bridging the gap at its own pickup.
fn line(b: &Board, size: P, count: i32, edge: i32, dir: u8, fuel: &str) -> Answer<Board> {
    let db = data();
    let mut loads = vec![0f64; size.0 as usize];
    for e in &b.entities {
        if e.pos.inside(size) {
            loads[e.pos.0 as usize] += db.heat_watts.get(&e.name).copied().unwrap_or_default();
        }
    }
    let mut total = 0.;
    for w in &mut loads {
        total += *w;
        *w = total;
    }
    let at = |x, y| P(x, edge).step((dir + 2) % 4, y);
    let mut group = Board::default();
    add_tower(&mut group, at(3, 3), at(1, 2).1, fuel)?;
    group.port(at(0, 1), fuel, false)?;
    group.belt(at(1, 1), dir)?;
    group.tag(at(1, 1), fuel);
    let clear = |q: &P| !b.occ.contains_key(q) && !b.reserved.contains(q);
    let mut previous = 3;
    let mut start = 2;
    for i in 1..count {
        let target = loads.partition_point(|w| *w < total * i as f64 / count as f64) as i32;
        let upper = size.0 - 4 - 5 * (count - i - 1);
        let x = (previous + 5..=upper)
            .filter(|&x| {
                square(at(x, 3), 3).all(|q| clear(&q)) && (1..=3).all(|y| clear(&at(x + 2, y)))
            })
            .min_by_key(|&x| ((x - target).abs(), x))
            .ok_or("供热源之间没有可用的间隔")?;
        for u in start..=x {
            group.add(HEAT, at(u, 1), N, json!({}))?;
        }
        controlled_at(&mut group, at(x, 3), at(x + 1, 1), dir, fuel)?;
        if i + 1 < count {
            for y in 1..=3 {
                group.add(HEAT, at(x + 2, y), N, json!({}))?;
            }
        }
        start = x + 3;
        previous = x;
    }
    for x in 1..=previous + 1 {
        let p = at(x, 0);
        group.belt(p, if x == previous + 1 { (dir + 2) % 4 } else { E })?;
        group.tag(p, fuel);
    }
    if !group.occ.keys().all(|q| q.inside(size) && clear(q)) {
        return Err("供热干线与现有设备重叠".into());
    }
    Ok(group)
}

pub(super) fn reserve(b: &mut Board, size: P, count: i32, trial: usize, fuel: &str) -> Answer<()> {
    let mut candidates = Vec::new();
    if matches!(spacing(trial), Spacing::Central | Spacing::Shared) {
        let mut empty = vec![true; size.1 as usize];
        for p in b.occ.keys().chain(&b.reserved).filter(|p| p.inside(size)) {
            empty[p.1 as usize] = false;
        }
        let mut y = 0;
        let mut slots = Vec::new();
        while y < empty.len() {
            if !empty[y] {
                y += 1;
                continue;
            }
            let start = y;
            while y < empty.len() && empty[y] {
                y += 1;
            }
            if start > 0 && y < empty.len() && y - start >= 5 {
                slots.push((start + (y - start - 5) / 2) as i32);
            }
        }
        slots.sort_by_key(|y| (2 * y + 5 - size.1).abs());
        for start in slots {
            let mut options = [(start + 4, S), (start, N)];
            if trial % 2 == 1 {
                options.reverse();
            }
            candidates.extend(options);
        }
    }
    let mut edges = [(0, N), (size.1 - 1, S)];
    if trial % 2 == 1 {
        edges.reverse();
    }
    candidates.extend(edges);
    for (edge, dir) in candidates {
        if let Ok(group) = line(b, size, count, edge, dir, fuel) {
            return b.append(&group, P(0, 0));
        }
    }
    let slack = size.1 - (count * 3 + 1);
    if slack < 0 || size.0 < 7 {
        return Err(format!("供热区没有容纳 {count} 座塔的空间"));
    }
    let preferred = slack * [2, 1, 3, 0, 4][trial % 5] / 4;
    let mut starts = (0..=slack).collect::<Vec<_>>();
    starts.sort_unstable_by_key(|&y| ((y - preferred).abs(), y));
    let down = bank(count, S, fuel)?;
    let up = bank(count, N, fuel)?;
    for y in starts {
        for group in if trial.is_multiple_of(2) {
            [&down, &up]
        } else {
            [&up, &down]
        } {
            let offset = P(0, y);
            if group.occ.keys().all(|&p| {
                let q = p + offset;
                !b.occ.contains_key(&q) && !b.reserved.contains(&q)
            }) {
                return b.append(group, offset);
            }
        }
    }
    Err(format!("找不到容纳 {count} 座供热塔和共用燃料带的连续空位"))
}

/// Estimate the temperature drop on each shortest path. Loads touching several
/// equally close pipes share their power and converging branches add it.
fn branches(b: &Board, steps: &BTreeMap<P, usize>) -> (f64, BTreeMap<P, f64>) {
    let db = data();
    let mut root_load = BTreeMap::<P, f64>::new();
    let mut flow = BTreeMap::<P, f64>::new();
    for e in &b.entities {
        let Some(&load) = db.heat_watts.get(&e.name).filter(|&&w| w > 0.) else {
            continue;
        };
        if let Some(tower) = e
            .contact()
            .filter_map(|p| b.get(p))
            .find(|u| u.name == TOWER)
        {
            *root_load.entry(tower.pos).or_default() += load;
            continue;
        }
        let mut candidates = Vec::new();
        let mut best = usize::MAX;
        for p in e.contact() {
            if let Some(&d) = steps.get(&p) {
                if d < best {
                    best = d;
                    candidates.clear();
                }
                if d == best {
                    candidates.push(p);
                }
            }
        }
        let n = candidates.len().max(1) as f64;
        for p in candidates {
            *flow.entry(p).or_default() += load / n;
        }
    }
    let mut order = steps.keys().copied().collect::<Vec<_>>();
    order.sort_unstable_by_key(|p| std::cmp::Reverse(steps[p]));
    let mut drop = BTreeMap::<P, f64>::new();
    let mut rise = 0f64;
    for p in order {
        let q = flow.get(&p).copied().unwrap_or_default();
        let head = drop.get(&p).copied().unwrap_or_default() + 1. + q / 15e6;
        rise = rise.max(head);
        if steps[&p] == 1 {
            let mut centers = Vec::new();
            for &(dx, dy, d) in &db.thermal.ports {
                let center = p.step((d / 4) as u8, -1) - P(dx, dy);
                if b.get(center)
                    .is_some_and(|e| e.name == TOWER && e.pos == center)
                {
                    centers.push(center);
                }
            }
            let power = q / centers.len().max(1) as f64;
            for c in centers {
                *root_load.entry(c).or_default() += power;
            }
            continue;
        }
        let parent = |other: &P| steps.get(other) == Some(&(steps[&p] - 1));
        let upstream = p.neighbors().into_iter().filter(parent).count().max(1);
        for other in p.neighbors().into_iter().filter(parent) {
            *flow.entry(other).or_default() += q / upstream as f64;
            let v = drop.entry(other).or_default();
            *v = v.max(head);
        }
    }

    (rise, root_load)
}

pub(crate) fn profile(
    b: &Board,
    watts: f64,
    count: usize,
    steps: &BTreeMap<P, usize>,
) -> Answer<(i64, u64)> {
    if count == 0 {
        return Err("寒冷地表缺少供热塔".into());
    }
    let db = data();
    let t = &db.thermal;
    let longest = steps.values().copied().max().unwrap_or(0) as f64;
    let target = |rise: f64| 10 * ((t.freezing + 30. + rise) / 10.).ceil() as i64;
    let uniform = target(longest * (1. + watts / 15e6));
    if count <= 2 && (uniform as f64) < t.maximum {
        return Ok((uniform, startup(watts, count, steps.values().copied())));
    }
    let (rise, _) = branches(b, steps);
    // Allow for load balancing across the tower faces and the ignition bridge.
    let average = watts / count as f64;
    let span = if count > 2 { count + 1 } else { count - 1 };
    let bound = rise.max(longest * (1. + average / 15e6)) + span as f64 * (1. + watts / 15e6);
    let temperature = target(bound);
    if (temperature as f64) >= t.maximum {
        return Err(format!("最远热管温差超过允许范围，需要 {temperature}°C"));
    }
    // The edge tower thaws a distributed feeder in sequence. Most of the
    // machines already draw heat while the last branches are still cold.
    let draw = if count > 2 { 0.75 } else { 0.5 };
    let seconds = compact::startup_gradient(
        watts * draw,
        count,
        steps.values().copied(),
        bound / longest.max(1.),
    );
    Ok((temperature, seconds))
}

pub(super) fn required(b: &Board) -> usize {
    (heating(b) / super::tower_watts()).ceil() as usize
}

/// The unconnected board still contains only the independent heating
/// equipment and fixed production cells. Keep their interface pins and
/// circuit identifiers stable while replacing the whole fuel line.
pub(super) fn rebuild(
    base: &Board,
    size: P,
    links: &[Link],
    trial: usize,
    count: usize,
) -> Answer<Board> {
    let fuel = &base.ports.first().ok_or("供热塔缺少燃料入口")?.1;
    if !can_feed(count as i32, fuel) {
        return Err("供热燃料带峰值不足".into());
    }
    let mut b = base.clone();
    let removed = b
        .entities
        .iter()
        .filter(|e| {
            matches!(e.name.as_str(), HEAT | TOWER)
                || (matches!(e.name.as_str(), LOAD | TURBO | "burner-inserter")
                    && e.cargo.contains(fuel))
        })
        .map(|e| e.pos)
        .collect::<BTreeSet<_>>();
    b.wires.retain(|w| {
        !removed.contains(&b.entities[w[0] - 1].pos) && !removed.contains(&b.entities[w[2] - 1].pos)
    });
    crossings::remove(&mut b, &removed);
    b.ports.retain(|(p, _, _)| !removed.contains(p));
    let existing = b.ports.len();
    b.reserved.extend(terminals(base, links));
    reserve(&mut b, size, count as i32, trial, fuel)?;
    b.ports.rotate_left(existing);
    b.reserved.clone_from(&base.reserved);
    Ok(b)
}

/// Crossing a belt may add two hot underground mouths. After routing, use
/// the realized load to request more sources on the existing fuel line.
pub(super) fn augment(b: &mut Board, size: P) -> Answer<()> {
    let db = data();
    let demand = heating(b);
    let need = (demand / super::tower_watts()).ceil() as usize;
    let mut sources = b
        .entities
        .iter()
        .filter(|e| e.name == TOWER)
        .map(|e| e.pos)
        .collect::<Vec<_>>();
    if sources.len() >= need {
        return Ok(());
    }
    let fuel = b.ports[0].1.clone();
    if !can_feed(need as i32, &fuel) {
        return Err("供热燃料带峰值不足".into());
    }
    let Some(dir) = b
        .entities
        .iter()
        .find(|e| {
            e.name == "burner-inserter"
                && matches!(e.d, N | S)
                && b.get(e.pos.step(e.d, -1)).is_some_and(|t| t.name == TOWER)
        })
        .map(|e| e.d)
    else {
        return Err("现有供热塔没有可扩展的共用燃料带".into());
    };
    let edge = sources.iter().min_by_key(|p| p.0).unwrap().step(dir, 3).1;
    let at = |x, y| P(x, edge).step((dir + 2) % 4, y);
    let mut weights = vec![0f64; size.0 as usize];
    for e in &b.entities {
        weights[e.pos.0 as usize] += db.heat_watts.get(&e.name).copied().unwrap_or_default();
    }
    while sources.len() < need {
        let (_, loads) = branches(b, &super::distances(b, false)?);
        let distance = |x: i32| {
            sources
                .iter()
                .map(|p| (p.0 - x).abs())
                .min()
                .unwrap_or_default()
        };
        let best = (3..size.0 - 3)
            .filter(|&x| {
                let clear = |p: P| !b.occ.contains_key(&p) && !b.reserved.contains(&p);
                let heat = |p: P| b.get(p).is_some_and(|e| e.name == HEAT);
                square(at(x, 3), 3).all(clear)
                    && clear(at(x + 2, 2))
                    && clear(at(x + 2, 3))
                    && (x..=x + 2).all(|i| heat(at(i, 1)))
                    && b.get(at(x + 1, 0))
                        .is_some_and(|e| e.name == TURBO && e.d == E && e.cargo.contains(&fuel))
            })
            .max_by_key(|&x| {
                let gain = weights
                    .iter()
                    .enumerate()
                    .map(|(i, w)| {
                        let q = i as i32;
                        (distance(q) - (q - x).abs()).max(0) as f64 * w
                    })
                    .sum::<f64>();
                // Demand behind a shared pipe is limited by the supplying
                // tower and the thermal path, even if the consumers are far away.
                let relief = loads
                    .iter()
                    .map(|(p, w)| {
                        (*w - super::tower_watts()).max(0.) / (1. + (p.0 - x).abs() as f64)
                    })
                    .sum::<f64>();
                (relief as i64, gain as i64, distance(x))
            })
            .ok_or_else(|| format!("供热负荷 {demand} W 需要 {need} 座塔，燃料干线缺少空位"))?;
        let center = at(best, 3);
        let socket = at(best + 1, 1);
        let bridge = at(best + 2, 2);
        let id = b.occ.remove(&socket).unwrap();
        b.entities[id].pos = bridge;
        b.occ.insert(bridge, id);
        b.add(HEAT, at(best + 2, 3), N, json!({}))?;
        controlled_at(b, center, socket, dir, &fuel)?;
        sources.push(center);
    }
    Ok(())
}
