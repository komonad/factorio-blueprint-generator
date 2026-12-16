//! Direct-insertion groups with a shared intermediate or a central consumer.

mod coverage;
use super::{needs, provider, Block};
use crate::board::*;
use crate::catalog::data;
use crate::geometry::fluid_sockets;
use crate::inserters::{extract_capacity, product_slots, throughput};
use crate::plan::{Plan, Process, EPS};
use crate::weave;
use serde_json::json;

pub(super) fn single(plan: &Plan, name: &str, size: i32) -> Option<usize> {
    let i = provider(plan, name)?;
    let op = &plan.processes[i];
    (!data().is_fluid(name) && op.outputs.len() == 1 && data().machines[&op.machine].size == size)
        .then_some(i)
}

pub(super) fn solid_inputs(op: &Process) -> impl Iterator<Item = &str> {
    op.inputs
        .keys()
        .map(String::as_str)
        .filter(|k| !data().is_fluid(k))
}

/// Register every physical socket, including unused alternatives. A manifold
/// can cover one shared opening with a tunnel when its mate already has pipe.
pub(super) fn unit(
    block: &mut Block,
    plan: &Plan,
    step: usize,
    p: P,
    d: u8,
    work: f64,
) -> Option<()> {
    let op = &plan.processes[step];
    if work <= 0. || work > op.capacity(16) + EPS {
        return None;
    }
    block.machine(plan, step, p, d, work).ok()?;
    let b = &mut block.cell.board;
    let ports = fluid_sockets(&op.machine, &op.recipe, d).ok()?;
    for socket in &ports {
        let at = p + P(socket.dx, socket.dy);
        let k = &socket.fluid;
        if b.openings
            .insert(at, k.clone())
            .is_some_and(|old| old != *k)
        {
            return None;
        }
        b.faces.push((at, socket.direction, k.clone()));
        if socket.primary {
            let attached = ports
                .iter()
                .filter(|a| a.fluid == *k && a.inlet == socket.inlet)
                .any(|a| {
                    b.pipes
                        .get(k)
                        .is_some_and(|v| v.contains(&(p + P(a.dx, a.dy))))
                });
            if !attached {
                b.pipe(at, k).ok()?;
            }
        }
    }
    Some(())
}

/// The inserter direction in an exchange string points back to its pickup.
pub(super) fn arm(b: &mut Board, p: P, travel: u8, kind: &str, items: &[&str]) -> Option<()> {
    b.add(kind, p, (travel + 2) % 4, json!({})).ok()?;
    for k in items {
        b.tag(p, k);
    }
    Some(())
}

// Reserve pickup and discharge time for competition with nearby arms.
pub(super) const HAND_USE: f64 = 0.93;

fn effective_slots(item: &str, slots: usize) -> f64 {
    data().stack(item).min(slots) as f64 / slots as f64
}

pub(super) fn pickup_count(items: &[(&str, f64)], machines: f64) -> usize {
    let effort = items
        .iter()
        .map(|&(k, q)| q / effective_slots(k, 12))
        .sum::<f64>();
    let mixed = if items.len() > 1 { 0.76 } else { 1. };
    (effort / (machines * throughput(BULK, "feed") * HAND_USE * mixed)).ceil() as usize
}

pub(super) fn pickup(b: &mut Board, p: P, d: u8, item: &str, rate: f64) -> Option<()> {
    let (kind, _) = [(BULK, 12), (STACK, 16)].into_iter().find(|&(kind, n)| {
        rate <= throughput(kind, "feed") * HAND_USE * effective_slots(item, n) + EPS
    })?;
    arm(b, p, d, kind, &[item])
}

pub(super) fn discharge_count(item: &str, rate: f64) -> usize {
    let peak = extract_capacity(data().stack(item).min(16)) * HAND_USE;
    (rate / peak).ceil() as usize
}

pub(super) fn discharge(b: &mut Board, p: P, d: u8, item: &str, rate: f64) -> Option<()> {
    let limit = data().stack(item);
    let required = rate / HAND_USE;
    if !(required > 0. && required <= extract_capacity(limit.min(16)) + EPS) {
        return None;
    }
    let arm = crate::inserters::output(item);
    if arm != STACK && required > crate::inserters::drop_limit(item) + EPS {
        return None;
    }
    let attrs = product_slots(item, required, limit);
    b.add(arm, p, (d + 2) % 4, attrs).ok()?;
    b.tag(p, item);
    Some(())
}

pub(super) fn direct(b: &mut Board, points: &[P], d: u8, item: &str, rate: f64) -> Option<()> {
    let (count, kind) = [(BULK, 12), (STACK, 16)]
        .into_iter()
        .map(|(kind, n)| {
            let capacity = throughput(kind, "direct") * effective_slots(item, n);
            ((rate * 1.04 / capacity).ceil() as usize, kind)
        })
        .min_by_key(|&(count, _)| count)?;
    if count == 0 {
        return None;
    }
    for &p in points.get(..count)? {
        arm(b, p, d, kind, &[item])?;
    }
    Some(())
}

/// Pool service only when these machines feed the same adjacent consumer
/// or draw from the same producer. Different stations retain separate loads.
pub(super) fn pool(block: &mut Block, count: usize) -> Option<()> {
    let work = &mut block.cell.services;
    let first = work.len().checked_sub(count)?;
    let tail = work.split_off(first + 1);
    for s in tail {
        if s.step != work[first].step {
            return None;
        }
        work[first].required += s.required;
        work[first].centers.extend(s.centers);
    }
    Some(())
}

pub(super) fn belt(b: &mut Board, p: P, d: u8, item: &str) -> Option<()> {
    b.belt(p, d).ok()?;
    b.tag(p, item);
    Some(())
}

fn tunnel(b: &mut Board, p: P, q: P, d: u8, k: &str) -> Option<()> {
    let n = p.distance(q);
    if n < 2 || n > crate::inserters::tiers().primary().reach() || p.step(d, n) != q {
        return None;
    }
    b.underground(p, q, d, 1).ok()?;
    b.tag(p, k);
    b.tag(q, k);
    Some(())
}

struct FurnaceGroup<'a> {
    output: usize,
    feed: usize,
    intermediate: &'a str,
    input: &'a str,
    casting: Option<(&'a str, usize)>,
    auxiliary: Option<&'a str>,
}

fn furnace_group<'a>(plan: &'a Plan, item: &str) -> Option<FurnaceGroup<'a>> {
    let output = single(plan, item, 3)?;
    let r = &plan.processes[output];
    let mut furnace = None;
    let mut casting = None;
    let mut auxiliary = None;
    for k in r.inputs.keys() {
        if data().is_fluid(k) {
            return None;
        }
        if let Some(j) = provider(plan, k) {
            let op = &plan.processes[j];
            if op.inputs.len() == 1 && op.outputs.len() == 1 {
                let a = op.inputs.keys().next()?.as_str();
                if op.machine == "electric-furnace"
                    && plan.inputs_s.contains_key(a)
                    && !data().is_fluid(a)
                {
                    if furnace.replace((j, k.as_str(), a)).is_some() {
                        return None;
                    }
                    continue;
                }
                if op.machine == "foundry" && data().is_fluid(a) {
                    if casting.replace((k.as_str(), j)).is_some() {
                        return None;
                    }
                    continue;
                }
            }
        }
        if auxiliary.replace(k.as_str()).is_some() {
            return None;
        }
    }
    let (feed, intermediate, input) = furnace?;
    if casting.is_none() && auxiliary.is_some() {
        return None;
    }
    Some(FurnaceGroup {
        output,
        feed,
        intermediate,
        input,
        casting,
        auxiliary,
    })
}

/// A feeder with one usable contact must also absorb short bursts when a
/// neighboring machine runs faster. Keep the largest full grip that fits.
fn feeder(b: &mut Board, p: P, d: u8, k: &str, q: f64, mode: &str) -> Option<()> {
    let kind = [(STACK, 16), (BULK, 12)]
        .into_iter()
        .find(|&(name, n)| q <= throughput(name, mode) * effective_slots(k, n) * HAND_USE + EPS)?
        .0;
    arm(b, p, d, kind, &[k])
}

/// The outside bands of a closed group can be the only sites that
/// cover its end machines. Seed a row at each of the three offsets
/// when free placement strands one of those machines.
fn seed_bands(b: &mut Board, block: &Block, first: P, last: P, phase: i32) -> Option<()> {
    let customers = block
        .cell
        .services
        .iter()
        .filter(|s| s.step == block.cell.step)
        .flat_map(|s| s.centers.iter().copied())
        .collect::<Vec<_>>();
    for y in [first.1 + 1, last.1 - 2] {
        for x in first.0 + 2..last.0 - 2 {
            if (x - phase).rem_euclid(3) != 0 {
                continue;
            }
            let pos = P(x, y) - first;
            if !customers
                .iter()
                .any(|&p| (x - p.0).abs() <= 5 && (y - p.1).abs() <= 5)
            {
                continue;
            }
            if square(pos, 3).all(|q| b.get(q).is_none() && !b.reserved.contains(&q)) {
                b.beacon(pos).ok()?;
            }
        }
    }
    Some(())
}

/// Find a local cover while keeping terminal approaches open. A furnace
/// group keeps only the interior anchors so neighboring rows can share
/// its outer bands. Global placement still sees the full service list.
fn prefill(
    plan: &Plan,
    mut block: Block,
    trial: usize,
    margin: f64,
    share: bool,
    variant: usize,
    boxes: &[(P, P)],
) -> Option<Block> {
    let c = &block.cell;
    let mut local = c.clone();
    for svc in &mut local.services {
        svc.required *= margin;
    }
    for &(first, last) in boxes {
        let offset = P(0, 0) - first;
        let mut b = Board::default();
        b.append(&c.board, offset).ok()?;
        for f in &c.inputs {
            b.reserved.insert(f.pin.shift(offset).before());
        }
        for f in &c.outputs {
            let end = f.pin.shift(offset).next();
            b.reserved.insert(end);
            b.reserved.insert(end.step(f.pin.d, 1));
        }
        if !share {
            for p in b.terminals.values().flatten() {
                b.reserved.insert(p.step(W, 1));
            }
        }
        let attempts = if share || !plan.processes[c.step].beacons {
            1
        } else {
            4
        };
        let Some(covered) = (0..attempts).find_map(|phase| {
            let mut test = b.clone();
            if phase > 0 {
                seed_bands(&mut test, &block, first, last, phase - 1)?;
            }
            crate::towers::assign_compact(
                &mut test,
                last - first,
                &[],
                plan,
                std::slice::from_ref(&local),
                &[offset],
                trial,
            )
            .ok()?;
            Some(test)
        }) else {
            continue;
        };
        let window = coverage::Window {
            board: &b,
            size: last - first,
            offset,
            share,
        };
        let points = window.choose(plan, &block, &covered, variant);
        for &p in &points {
            block.cell.board.beacon(p).ok()?;
        }
        block.details["beacons"] = json!(points.len());
        return block.finish().ok();
    }
    None
}

#[derive(Clone, Copy)]
pub(super) struct StarLayout {
    pub pitch: Option<i32>,
    pub paired_pickups: bool,
    pub open: bool,
    pub rim: usize,
}

/// Three or four furnaces feed one central machine. The fourth position
/// can supply a second material directly from a fluid-fed machine.
pub(super) fn star_variant(
    plan: &Plan,
    item: &str,
    qty: f64,
    trial: usize,
    variant: usize,
    layout: StarLayout,
) -> Option<Block> {
    let FurnaceGroup {
        output,
        feed,
        intermediate,
        input,
        casting,
        auxiliary,
    } = furnace_group(plan, item)?;
    if !(qty > 0. && qty <= 115_f64.min(data().belt_rate(item) / 2.)) {
        return None;
    }
    let consumer = &plan.processes[output];
    let work = needs(plan, output, item, qty);
    let goods = work * consumer.inputs[intermediate];
    let smelt = needs(plan, feed, intermediate, goods);
    let raw = smelt * plan.processes[feed].inputs[input];
    let cast = casting.map_or(0., |(k, _)| work * consumer.inputs[k]);
    let extra = auxiliary.map_or(0., |k| work * consumer.inputs[k]);
    let count = if casting.is_some() { 3 } else { 4 };
    let n = count as f64;
    let lower = raw * 2. / n;
    if lower > 225. || lower > data().belt_rate(input) + EPS {
        return None;
    }
    let least = [
        raw / n / 65.,
        goods / n / 78.,
        extra / 62.,
        cast / 110.,
        qty / 70.,
        1.04 * work / consumer.capacity(8),
        1.04 * smelt / n / plan.processes[feed].capacity(8),
    ]
    .into_iter()
    .fold(1., f64::max)
    .ceil() as i32;
    // A five-tile caster reaches one tile farther than a three-tile furnace.
    let pitch = layout
        .pitch
        .unwrap_or([9, 10, 8, 11][trial % 4])
        .max(if casting.is_some() { 9 } else { 8 });
    let upper = least.max(
        (1.04 * work / consumer.capacity(4))
            .max(1.04 * smelt / n / plan.processes[feed].capacity(4))
            .ceil() as i32,
    );
    let build = |groups: i32| -> Option<Block> {
        let g = groups as f64;
        let mut block = Block::new("star", output);
        let mut tracks = [Vec::new(), Vec::new()];
        let mut partitions = Vec::new();
        for i in 0..groups {
            let x = i * pitch;
            let first = block.cell.services.len();
            unit(&mut block, plan, output, P(x, 0), N, work / g)?;
            if let Some((k, j)) = casting {
                unit(
                    &mut block,
                    plan,
                    j,
                    P(x + 3, -5),
                    S,
                    needs(plan, j, k, cast / g),
                )?;
                feeder(
                    &mut block.cell.board,
                    P(x + 1, -2),
                    S,
                    k,
                    cast / g,
                    "direct",
                )?;
            }
            for (side, sign) in [-1, 1].into_iter().enumerate() {
                let inward = if sign < 0 { S } else { N };
                for dx in [-1, 1] {
                    if casting.is_some() && sign < 0 && dx > 0 {
                        continue;
                    }
                    let cx = x + 2 * dx;
                    unit(&mut block, plan, feed, P(cx, sign * 4), N, smelt / g / n)?;
                    let b = &mut block.cell.board;

                    feeder(b, P(cx, sign * 6), inward, input, raw / g / n, "feed")?;
                    direct(
                        b,
                        &[P(x + dx, sign * 2)],
                        inward,
                        intermediate,
                        goods / g / n,
                    )?;
                    tracks[side].push(cx);
                }
            }
            pool(&mut block, count)?;
            partitions.push((first..block.cell.services.len()).collect::<Vec<_>>());
            if let Some(k) = auxiliary {
                let pin = P(x, [-13, -10, -8][layout.rim]);
                let b = &mut block.cell.board;
                pickup(b, P(x, -2), S, k, extra / g)?;
                tunnel(b, pin.step(S, 1), P(x, -3), S, k)?;
                belt(b, pin, S, k)?;
                block.inlet(k, extra / g, Pin::new(pin, S), false);
            }
            let b = &mut block.cell.board;
            feeder(b, P(x + 2, 1), E, item, qty / g, "extract")?;
            if i == 0 {
                belt(b, P(x + 3, 1), E, item)?;
            } else {
                tunnel(b, P(x - pitch + 4, 1), P(x + 3, 1), E, item)?;
            }
        }
        for (side, points) in tracks.iter().enumerate() {
            let y = if side == 0 { -7 } else { 7 };
            let q = raw * points.len() as f64 / n / g;
            let start = P(*points.first()?, y);
            let end = P(*points.last()?, y);
            if casting.is_some() && side == 0 {
                if layout.paired_pickups
                    && points.len() == 2
                    && q <= 120.
                    && start.distance(end) <= crate::inserters::tiers().primary().reach()
                {
                    tunnel(&mut block.cell.board, start, end, E, input)?;
                    block.inlet(input, q, Pin::new(start, E), false);
                    block.cell.board.reserved.insert(end.step(E, 1));
                } else {
                    for &px in points {
                        let at = P(px, y);
                        belt(&mut block.cell.board, at, E, input)?;
                        block.inlet(input, q / g, Pin::new(at, E), false);
                    }
                }
            } else {
                for x in start.0..=end.0 {
                    belt(&mut block.cell.board, P(x, y), E, input)?;
                }
                block.cell.board.reserved.insert(end.step(E, 1));
                block.inlet(input, q, Pin::new(start, E), q > 110.);
            }
        }
        block.outlet(item, qty, Pin::new(P((groups - 1) * pitch + 3, 1), E));
        let mut chain = vec![intermediate];
        if let Some((k, _)) = casting {
            chain.push(k);
        }
        block.details = json!({"item":item,"groups":groups,"count":groups,"rate":qty,"pitch":pitch,"chain":chain,"flow_groups":partitions});
        if layout.open {
            return block.finish().ok();
        }
        let head = (groups - 1) * pitch;
        let (lo, hi) = block.cell.board.bounds();
        let boxes = [
            (P(-7, lo.1 - 3), P(head + 8, hi.1 + 3)),
            (P(-8, lo.1 - 3), P(head + 9, hi.1 + 3)),
            (P(-9, lo.1 - 6), P(head + 10, hi.1 + 6)),
        ];
        prefill(plan, block, trial, 1.04, true, variant, &boxes)
    };
    (least..=upper.min(320 / pitch)).find_map(build)
}

struct Fan<'a> {
    output: usize,
    bridge: usize,
    center: &'a str,
    raw: &'a str,
    sides: [&'a str; 2],
    leaves: [(&'a str, usize); 2],
    liquid: &'a str,
}

fn fan_shape<'a>(plan: &'a Plan, item: &str) -> Option<Fan<'a>> {
    let output = single(plan, item, 3)?;
    let op = &plan.processes[output];
    if op.inputs.len() != 3 {
        return None;
    }
    let mut stream = solid_inputs(op).collect::<Vec<_>>();
    stream.sort_by(|a, b| op.inputs[*b].total_cmp(&op.inputs[*a]));
    let &[center, s1, s2] = stream.as_slice() else {
        return None;
    };
    if op.inputs[center] < 2. * (op.inputs[s1] + op.inputs[s2]) {
        return None;
    }
    let bridge = single(plan, center, 3)?;
    let z = &plan.processes[bridge];
    if z.inputs.len() != 3 {
        return None;
    }
    let raw = solid_inputs(z).find(|k| plan.inputs_s.contains_key(*k))?;
    let mut leaves = Vec::new();
    let mut liquid = None;
    for k in solid_inputs(z).filter(|k| *k != raw) {
        let j = single(plan, k, 5)?;
        let leaf = &plan.processes[j];
        if leaf.inputs.len() != 1 || leaf.machine != "foundry" {
            return None;
        }
        let fluid = leaf.inputs.keys().next()?.as_str();
        if !data().is_fluid(fluid) || liquid.replace(fluid).is_some_and(|old| old != fluid) {
            return None;
        }
        leaves.push((k, j));
    }
    let load =
        |&(k, j): &(&str, usize)| needs(plan, j, k, z.inputs[k]) / plan.processes[j].capacity(7);
    leaves.sort_by(|u, v| load(u).total_cmp(&load(v)));
    Some(Fan {
        output,
        bridge,
        center,
        raw,
        sides: [s1, s2],
        leaves: leaves.try_into().ok()?,
        liquid: liquid?,
    })
}

fn ingredients(
    block: &mut Block,
    ingredients: [&str; 2],
    rates: [f64; 2],
    y: i32,
    side_ports: bool,
) -> Option<()> {
    let pin = P(-7, y);
    block.cell.board.add(EXPRESS, pin, E, json!({})).ok()?;
    for ((k, q), toward) in ingredients.into_iter().zip(rates).zip([S, N]) {
        let port = if side_ports {
            Pin::new(pin, toward)
        } else {
            let elbow = P(pin.0, y + if toward == S { -1 } else { 1 });
            let entry = elbow.step(W, 1);
            block.cell.board.add(EXPRESS, entry, E, json!({})).ok()?;
            block
                .cell
                .board
                .add(EXPRESS, elbow, toward, json!({}))
                .ok()?;
            Pin::new(entry, E)
        };
        block.inlet(k, q, port, false);
    }
    Some(())
}

/// One raw belt may serve two adjacent pickup tiles. A mouth at the first
/// pickup lets the link pass underneath the first station and its beacons.
#[derive(Clone, Copy)]
pub(super) struct FanLayout {
    pub pitch: i32,
    pub serial: bool,
    pub split: bool,
    pub recessed: bool,
}

fn raw_belts(
    block: &mut Block,
    stations: &[i32],
    sign: i32,
    item: &str,
    per_pickup: f64,
    layout: FanLayout,
) -> Option<()> {
    let inward = if sign < 0 { S } else { N };
    let reach = crate::inserters::tiers().primary().reach();
    let pitch = stations.get(1).copied().unwrap_or(0);
    let paired =
        layout.serial && 2. * per_pickup <= data().belt_rate(item).min(215.) && pitch <= reach + 3;
    for (batch, part) in stations.chunks(if paired { 2 } else { 1 }).enumerate() {
        let x = part[0];
        let y = 4 * sign;
        let quantity = per_pickup * part.len() as f64;
        // A recessed pickup uses the mouth as its own port. A side entry
        // keeps the bend outside the beacon band and has its own approach.
        let pos = if layout.recessed && layout.split {
            let p = P(x - 5, 15 * sign);
            block.inlet(item, quantity, Pin::new(p, inward), quantity > 110.);
            p
        } else {
            let line = if layout.split { 17 } else { 18 + batch as i32 };
            let start = if layout.split { x - 7 } else { -9 };
            let d = if layout.split && batch > 0 { inward } else { E };
            block.inlet(
                item,
                quantity,
                Pin::new(P(start, line * sign), d),
                quantity > 110.,
            );
            for u in start..x - 5 {
                belt(&mut block.cell.board, P(u, line * sign), E, item)?;
            }
            for v in 17..=line {
                belt(&mut block.cell.board, P(x - 5, v * sign), inward, item)?;
            }
            P(x - 5, 16 * sign)
        };
        let b = &mut block.cell.board;
        tunnel(b, pos, P(x - 5, 6 * sign), inward, item)?;
        belt(b, P(x - 5, 5 * sign), inward, item)?;
        belt(b, P(x - 5, y), E, item)?;
        belt(b, P(x - 4, y), E, item)?;
        if let Some(&next) = part.get(1) {
            let exit = (x - 3 + reach).min(next - 4);
            tunnel(b, P(x - 3, y), P(exit, y), E, item)?;
            for u in exit + 1..next - 3 {
                belt(b, P(u, y), E, item)?;
            }
        }
        belt(b, P(*part.last()? - 3, y), (inward + 2) % 4, item)?;
    }
    Some(())
}

/// The fluid header connects the outer shared sockets. Two interior arms
/// pass above its tunnel to serve the two opposing intermediate machines.
fn manifold(b: &mut Board, x: i32, previous: Option<i32>, item: &str) -> Option<()> {
    if let Some(prev) = previous {
        b.underground(P(prev + 5, -3), P(x - 5, -3), E, 3).ok()?;
    } else {
        b.pipe(P(x - 5, -3), item).ok()?;
    }
    for dx in [-4, -3, 3, 4] {
        b.pipe(P(x + dx, -3), item).ok()?;
    }
    b.underground(P(x - 2, -3), P(x + 2, -3), E, 3).ok()?;
    Some(())
}

pub(super) fn fan_variant(
    plan: &Plan,
    item: &str,
    qty: f64,
    trial: usize,
    allow_spur: bool,
    variant: usize,
    layout: FanLayout,
) -> Option<Block> {
    if !(qty > 0. && qty <= data().belt_rate(item)) {
        return None;
    }
    let Fan {
        output,
        bridge,
        center,
        raw,
        sides,
        leaves,
        liquid,
    } = fan_shape(plan, item)?;
    let root = &plan.processes[output];
    let z = &plan.processes[bridge];
    let crafts = needs(plan, output, item, qty);
    let supply = crafts * root.inputs[center];
    let work = needs(plan, bridge, center, supply);
    let raw_total = work * z.inputs[raw];
    let rates = sides.map(|k| crafts * root.inputs[k] / 2.);
    if rates.iter().any(|q| *q > 85.) {
        return None;
    }
    let mut groups = [
        crafts * 1.02 / 4. / root.capacity(8),
        raw_total / 2. / 78.,
        supply / 4. / 105.,
        work * 1.02 / 2. / z.capacity(8),
        qty / 4. / 70.,
    ]
    .into_iter()
    .fold(1., f64::max);
    for (k, j) in leaves {
        let volume = work * z.inputs[k];
        groups = groups
            .max(needs(plan, j, k, volume) * 1.02 / plan.processes[j].capacity(7))
            .max(volume / 2. / 110.);
    }
    let pitch = layout.pitch;
    // The shared manifold fits inside one fluid segment.
    let n = groups.ceil() as i32;
    if n > 320 / pitch {
        return None;
    }
    let g = n as f64;
    if pickup_count(&[(sides[0], rates[0]), (sides[1], rates[1])], 2. * g) > 1 {
        return None;
    }
    let xs = (0..n).map(|i| i * pitch).collect::<Vec<_>>();
    let last = *xs.last()?;
    let end = last + 9;
    let mut block = Block::new("fan", output);
    // Opposite rows converge on the two sides of the outlet. A full
    // outlet needs a queue on each row's last discharge only.
    let buffered = allow_spur && qty + EPS >= data().belt_rate(item);
    let windows = xs
        .iter()
        .flat_map(|&x| {
            [-2, 2].map(|dx| {
                (
                    x + dx - 1,
                    x + dx + 1,
                    usize::from(!(buffered && x == last && dx > 0)),
                    1,
                )
            })
        })
        .collect::<Vec<_>>();
    let start = [weave::DORMANT, 0];
    let path = weave::schedule_windows(-6, last + 6, &windows, start, Some(0))?;
    let mut buffers = Vec::new();
    let mut serial_pairs = 0;
    for sign in [-1, 1] {
        let inward = if sign < 0 { S } else { N };
        let outward = (inward + 2) % 4;
        let line = sign * 12;
        let [collect, feed] =
            weave::materialize(&mut block.cell.board, -6, line, &path, start, [E, E]).ok()?;
        ingredients(
            &mut block,
            sides,
            rates,
            line,
            layout.recessed && layout.split,
        )?;
        let b = &mut block.cell.board;
        for &x in &collect {
            b.tag(P(x, line), item);
        }
        for &x in &feed {
            for name in sides {
                b.tag(P(x, line), name);
            }
        }
        let stop = P(feed.last()? + 1, line);
        if b.get(stop).is_none() {
            b.reserved.insert(stop);
        }
        for x in collect.last()? + 1..end {
            belt(b, P(x, line), E, item)?;
        }
        for y in 1..=12 {
            belt(b, P(end, y * sign), inward, item)?;
        }
        for &x in &xs {
            unit(&mut block, plan, bridge, P(x, 5 * sign), N, work / (2. * g))?;
            for (dx, (leaf, _)) in [-1, 1].into_iter().zip(leaves) {
                let cx = x + dx * 2;
                unit(
                    &mut block,
                    plan,
                    output,
                    P(cx, 9 * sign),
                    N,
                    crafts / (4. * g),
                )?;
                let closest = |points: &[i32]| {
                    points
                        .iter()
                        .copied()
                        .filter(|u| (*u - cx).abs() <= 1)
                        .min_by_key(|u| (*u - cx).abs())
                };
                let b = &mut block.cell.board;
                arm(b, P(closest(&feed)?, 11 * sign), inward, BULK, &sides)?;
                let release = qty / (4. * g);
                if buffered && x == last && dx == 1 {
                    let hand = P(cx + 2, 10 * sign);
                    feeder(b, hand, E, item, release, "extract")?;
                    buffers.push([hand.0, hand.1]);
                    let join = (hand.0 + 1..end).find(|&u| {
                        b.get(P(u, line))
                            .is_some_and(|e| e.name == TURBO && e.d == E)
                    })?;
                    for u in hand.0 + 1..join {
                        belt(b, P(u, hand.1), E, item)?;
                    }
                    for row in 10..12 {
                        belt(b, P(join, row * sign), outward, item)?;
                    }
                } else {
                    feeder(
                        b,
                        P(closest(&collect)?, 11 * sign),
                        outward,
                        item,
                        release,
                        "extract",
                    )?;
                }
                feeder(
                    b,
                    P(x + dx, 7 * sign),
                    outward,
                    center,
                    supply / (4. * g),
                    "direct",
                )?;
                feeder(
                    b,
                    P(x + dx, 3 * sign),
                    outward,
                    leaf,
                    work * z.inputs[leaf] / (2. * g),
                    "direct",
                )?;
            }
            pool(&mut block, 2)?;
            feeder(
                &mut block.cell.board,
                P(x - 2, 4 * sign),
                E,
                raw,
                raw_total / (2. * g),
                "feed",
            )?;
        }
        let first = block.cell.inputs.len();
        raw_belts(&mut block, &xs, sign, raw, raw_total / (2. * g), layout)?;
        serial_pairs += xs.len() - (block.cell.inputs.len() - first);
    }
    let mut previous = None;
    for &x in &xs {
        manifold(&mut block.cell.board, x, previous, liquid)?;
        previous = Some(x);
        for (dx, (k, j)) in [-3, 3].into_iter().zip(leaves) {
            unit(
                &mut block,
                plan,
                j,
                P(x + dx, 0),
                S,
                needs(plan, j, k, work * z.inputs[k] / g),
            )?;
        }
    }
    // The casting sockets already share a fluid header. Only its inlet is
    // a routing terminal. Preserve fluid exclusion beside every local pipe.
    block.cell.board.terminals.get_mut(liquid)?.truncate(1);
    for x in end..=end + 1 {
        belt(&mut block.cell.board, P(x, 0), E, item)?;
    }
    block.outlet(item, qty, Pin::new(P(end + 1, 0), E));
    block.details = json!({"item":item,"count":4*n,"groups":n,"pitch":pitch,"rate":qty,
        "chain":[center,leaves[0].0,leaves[1].0],"buffered":buffered,"buffers":buffers,
        "serial_pairs":serial_pairs,"recessed_feeds":layout.recessed && layout.split});
    let boxes = [
        (P(-9, -15), P(end + 2, 16)),
        (P(-10, -15), P(end + 3, 16)),
        (P(-9, -16), P(end + 2, 17)),
        (P(-10, -17), P(end + 3, 18)),
    ];
    prefill(plan, block, trial, 1., false, variant, &boxes)
}

#[cfg(test)]
mod tests;
