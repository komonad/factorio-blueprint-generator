//! Two opposed delivery banks share a refinery, a beacon row for both
//! furnaces and a single fuel line. Local recycling takes half the fuel
//! directly, before the other half enters the line supplying the heaters.

use super::{rows::Frame, supply::attach, *};
use crate::fabric::Link;
use std::collections::BTreeSet;

mod packing;
#[cfg(test)]
mod tests;

// A bank spans two facing five-tile machines with a one-tile service aisle.
// Distances are measured from the fuel line.
const PITCH: i32 = 6;
const INNER: i32 = 2 * PITCH;
const REFINE: i32 = INNER + 4;
const FUEL_START: i32 = start::WIDTH + 8;
const FIRST_HEATER: i32 = FUEL_START + 2 + 5 + 4;
const MAKEUP: i32 = FIRST_HEATER + 7;
const FURNACE: i32 = MAKEUP + 10;

pub(super) fn eligible(c: &Cycle<'_>, f: &Frame, edge: i32) -> bool {
    let side = 2 * (INNER + 2 * PITCH + 9) + 1;
    f.panels == 2
        && edge >= side
        && [c.product, c.cooling, c.refining, c.smelt, c.makeup]
            .iter()
            .all(|op| op.beacons)
        && c.refining.runs_s <= c.refining.capacity(7) + EPS
        && c.makeup.runs_s <= c.makeup.capacity(4) + EPS
}

// Relative to the first furnace column and the shared beacon row. The
// last beacon leaves a tile clear beside the vertical return manifold.
fn mounts(n: i32) -> impl Iterator<Item = P> {
    [-6, 0, 6]
        .into_iter()
        .flat_map(|dx| [-6, 6].map(|dy| P(dx - 10, dy)))
        .chain([P(-4, 0)])
        .chain((0..4 * n - 2).step_by(3).map(|dx| P(dx, 0)))
}

fn furnaces(c: &Cycle<'_>, upper: i32) -> Answer<i32> {
    let need = c.smelt.runs_s / 2. * 1.05;
    for n in 2..=upper {
        let mut capacity = 0.;
        for i in 0..n {
            let hits = mounts(n)
                .filter(|&P(x, y)| (x - 4 * i).abs() <= 5 && (y - 5).abs() <= 5)
                .count();
            capacity += c.smelt.capacity(hits);
        }
        if capacity + EPS >= need {
            return Ok(n);
        }
    }
    Err("共用插件塔的冶炼排无法覆盖所需产量".into())
}

fn dimensions(c: &Cycle<'_>, template: &Frame) -> Answer<Frame> {
    let mut f = template.clone();
    f.spread_headers = true;
    let p = c.product;
    let loss = if f.buffered {
        p.capacity(5) - p.capacity(4)
    } else {
        0.
    };
    // Mirrored outlets run in pairs. The side buffer replaces one beacon
    // touching the terminal producer.
    let pairs = ((p.runs_s * 0.5 + loss - EPS) / (2. * p.capacity(5))).ceil() as i32;
    f.count = 2 * pairs.max(1);
    f.mid = INNER + 2 * PITCH + 10;
    f.supply = FURNACE;
    f.furnaces = furnaces(c, template.furnaces)?;
    f.first = f.supply + 4 * f.furnaces + PITCH;
    f.last = f.first + PITCH * (f.count + 1);
    Ok(f)
}

fn heaters(b: &mut Board, c: &Cycle<'_>, f: &Frame, trial: usize) -> Answer<()> {
    let k = c.combustible;
    let cap = data().belt_rate(k);
    let rate = c.fuel.runs_s * c.fuel.outputs[k];
    if rate > cap + EPS {
        return Err("供热公用带流量超出带宽".into());
    }
    let mut stops = BTreeSet::new();
    let end = f.last - 8;
    for s in [-1, 1] {
        let at = FUEL_START + 2 + 5 * i32::from(s < 0);
        attach(b, c.fuel, f.at(at, s, 4), E, Some(c.exhaust), None)?;
        for dx in [-2, 2] {
            hand(b, f.at(at + dx, s, 1), forward(s), k, true, false)?;
            stops.insert(at + dx);
        }
    }
    let mut tower = |col, sign| -> Answer<()> {
        crate::heat::self_fueled::install(b, f.at(col, sign, 3), forward(-sign), 0, k, 0)?;
        stops.insert(col);
        Ok(())
    };
    tower(FIRST_HEATER, 1)?;
    tower(FIRST_HEATER + 1, -1)?;
    // Alternating single and paired taps stay between the return mouths.
    // Snap the heater pitch to the two-machine repeat of the pipe header.
    let first = MAKEUP + 2 * PITCH;
    let run = end - PITCH - first;
    let intervals = ((run + 3 * PITCH - 1) / (3 * PITCH)).max(1);
    let base = f.first - 9;
    for j in 0..=intervals {
        let target = first + run * j / intervals;
        let col = if target >= base - 3 {
            base + (target - base + PITCH) / (2 * PITCH) * (2 * PITCH)
        } else {
            target
        };
        let sign = if j % 2 == 0 { 1 } else { -1 };
        tower(col, sign)?;
        if j % 2 == 1 {
            tower(col + 1, -sign)?;
        }
    }
    stops.extend([MAKEUP - 2, MAKEUP + 2, FUEL_START, end]);
    supply::span(
        b,
        P(0, f.mid),
        &stops.into_iter().collect::<Vec<_>>(),
        trial,
    )?;
    let load = (rate * 0.625).min(cap / 2.);
    crate::recovery::install(b, P(end, f.mid), E, -1, k, load, c.job)?;
    crate::recovery::absorb(b, P(end + 1, f.mid), E, 1, k, load, c.job)?;
    start::bridge(b, f.mid)
}

fn bank(b: &mut Board, c: &Cycle<'_>, f: &Frame, s: i32, trial: usize) -> Answer<Pin> {
    let p = |x, y| f.at(x, s, y);
    let x = MAKEUP;
    let a = INNER - 4;
    let m = REFINE;
    let k = solid(c.refining)?;

    let inlet = feed(c.refining)?;
    let toward = forward(-s);
    let away = forward(s);

    attach(b, c.makeup, p(x, 4), E, None, Some(c.back))?;
    hand(b, p(x + 2 * s, 1), toward, c.combustible, false, false)?;
    hand(b, p(x, 7), away, k, false, false)?;
    b.beacon(p(x + 6, 2))?;
    attach(b, c.refining, p(x, m), E, None, None)?;
    hand(b, p(x, m - 3), away, k, false, false)?;
    b.underground(p(x, m - 4), p(x, 8), toward, 1)?;
    hand(b, p(x - 3, m), W, inlet, false, false)?;
    let tap = p(x - 4, m);
    b.belt(tap, if s < 0 { S } else { E })?;
    for P(dx, dy) in mounts(f.furnaces) {
        b.beacon(p(f.supply + dx, m + dy))?;
    }
    // Each furnace row supplies a different product lane. The outer row
    // turns past the shared return before entering the loading belt.
    for side in [-1, 1] {
        let line = m + 8 * side;
        let furnace = m + 5 * side;
        let track = m + 2 * side;
        let inside = forward(-side * s);
        let outside = forward(side * s);
        let bend = x - 7;
        hand(b, p(x + 3, track), W, k, true, false)?;
        b.underground(p(x + 4, track), p(f.supply - 2, track), E, 1)?;
        b.belt(p(f.supply - 1, track), E)?;
        b.belt(p(bend, line), E)?;
        let mut stops = vec![bend + 1];
        for j in 0..f.furnaces {
            let col = f.supply + 4 * j;
            b.machine(c.smelt, p(col, furnace), N)?;
            hand(b, p(col, furnace - 2 * side), inside, k, false, false)?;
            hand(
                b,
                p(col, furnace + 2 * side),
                inside,
                solid(c.smelt)?,
                true,
                false,
            )?;
            if j > 0 {
                b.underground(p(col - 3, track), p(col, track), E, 1)?;
            } else {
                b.belt(p(col, track), E)?;
            }
            if j == f.furnaces - 1 {
                b.belt(p(col + 1, track), E)?;
            }
            stops.push(col);
        }
        if side < 0 {
            stops.push(f.first + 6);
            supply::span(b, p(0, line), &stops, trial)?;
        } else {
            let corner = f.first - 8;
            stops.push(corner);
            supply::span(b, p(0, line), &stops, trial)?;
            b.belt(p(corner, line), outside)?;
            b.underground(p(corner, line + 1), p(corner, line + 3), outside, 1)?;
            b.belt(p(corner, line + 4), E)?;
            b.underground(p(corner + 1, line + 4), p(corner + 10, line + 4), E, 1)?;
            for i in corner + 11..f.first + 6 {
                b.belt(p(i, line + 4), E)?;
            }
        }
    }
    // The makeup pump faces the near bank, with a second hot return
    // dropping through the aisle beside the furnace beacons.
    let mut q = f.clone();
    q.offset = a + 7;
    supply::header(b, c, &q, s)?;
    let trunk = f.first - 6;
    for dy in [0, 12, 24] {
        let z = a - 2 + dy;
        b.pipe(p(trunk, z), c.back)?;
        if dy < 24 {
            tube(b, p(trunk, z + 1), p(trunk, z + 11), away, c.back)?;
        }
    }
    for i in trunk + 1..f.first - 3 {
        b.pipe(p(i, a + 22), c.back)?;
    }
    Ok(Pin::new(tap, E))
}

fn ports(b: &mut Board, c: &Cycle<'_>, f: &Frame, plan: &Plan) -> Answer<()> {
    for item in plan.inputs_s.keys() {
        if b.ports.iter().any(|(_, name, _)| name == item) {
            continue;
        }
        let y = if c.makeup.inputs.contains_key(item) {
            f.mid + REFINE
        } else if c.refining.inputs.contains_key(item) {
            f.mid - REFINE - 4
        } else {
            return Err(format!("供料区缺少 {item} 的接入口"));
        };
        b.port(P(0, y), item, false)?;
    }
    Ok(())
}

pub(super) fn place(
    b: &mut Board,
    c: &Cycle<'_>,
    template: &Frame,
    plan: &Plan,
    trial: usize,
) -> Answer<(P, usize)> {
    let f = dimensions(c, template)?;
    let size = f.size();
    start::reserve(b, f.mid, c.job)?;
    let mut taps = Vec::new();
    for s in [-1, 1] {
        strip::fold::product(b, c, &f, INNER, s)?;
        taps.push(bank(b, c, &f, s, trial)?);
    }
    heaters(b, c, &f, trial)?;
    let raw = feed(c.refining)?;
    let origin = P(0, f.mid - REFINE);
    b.port(origin, raw, false)?;
    let mut from = Pin::new(origin, E);
    let mut links = packing::fill(b, c, &f, &taps, trial)?;
    let per_tap = c.refining.runs_s * c.refining.inputs[raw];
    for (j, to) in taps.into_iter().enumerate() {
        links.push(Link {
            from,
            to,
            item: raw.into(),
            rate: per_tap * (2 - j) as f64,
        });
        from = Pin::new(to.p, S);
    }
    ports(b, c, &f, plan)?;
    // Both coolant headers are already routed and balanced per bank. Their
    // taps stay outside the search for the remaining external supplies.
    let hot = b.pipes.remove(c.back).ok_or("未找到回流总管")?;
    let cold = b.pipes.remove(c.flow).ok_or("未找到冷却总管")?;
    b.reserved.extend(rect(P(f.first - 5, 0), size));
    let rounds = crate::heat::negotiate_headers(b, size, &links, c.job, trial)?;
    b.pipes.insert(c.back.into(), hot);
    b.pipes.insert(c.flow.into(), cold);
    b.reserved.clear();
    Ok((size, rounds))
}
