use super::rows::Frame;
use super::*;
use crate::fabric::Link;
use crate::heat::regulator::{self, Mode};

fn attach(
    b: &mut Board,
    op: &Process,
    p: P,
    d: u8,
    overflow: Option<&str>,
    manual: Option<&str>,
) -> Answer<()> {
    b.machine(op, p, d)?;
    for socket in crate::geometry::fluid_sockets(&op.machine, &op.recipe, d)? {
        let mut q = p + P(socket.dx, socket.dy);
        let k = socket.fluid;
        b.openings.insert(q, k.clone());
        if !socket.primary || Some(k.as_str()) == manual {
            continue;
        }
        let d = socket.direction;
        if Some(k.as_str()) == overflow {
            let center = q.step(d, 3).step(S, 1);
            let (inlet, outlet) = regulator::install(b, center, E, -1, &k, Mode::Overflow, 4500)?;
            if q.step(d, -1) != outlet {
                return Err("溢流泵未对准机器".into());
            }
            q = inlet;
        }
        b.pipe(q, &k)?;
        b.faces.push((q, d, k));
    }
    Ok(())
}

fn half(
    b: &mut Board,
    c: &Cycle<'_>,
    f: &Frame,
    s: i32,
    links: &mut Vec<Link>,
    trial: usize,
) -> Answer<()> {
    let p = |x, y| f.at(x, s, y);
    let out = forward(s);
    let inside = forward(-s);
    let (burn, separator, refine) = (
        start::WIDTH + if s < 0 { 15 } else { 10 },
        f.separator,
        f.supply - 10,
    );
    let energy = solid(c.fuel)?;
    let solid_feed = feed(c.refining)?;
    let center = f.offset;
    let line = center - 4;
    // Opposite donors place the separated solid and the smelted plates on
    // different lanes without a side loader.
    attach(b, c.fuel, p(burn, 4), E, Some(c.exhaust), None)?;
    for dx in [-2, 2] {
        hand(b, p(burn + dx, 1), out, energy, true, false)?;
    }
    attach(b, c.split, p(separator, line - 4), W, None, None)?;
    for dx in [-2, 0, 2] {
        hand(
            b,
            p(separator + dx, line - 1),
            inside,
            solid(c.split)?,
            true,
            false,
        )?;
    }
    b.beacon(p(separator - 5, line - 2))?;
    attach(b, c.makeup, p(refine, 4), E, None, Some(c.back))?;
    hand(b, p(refine + 2 * s, 1), inside, energy, false, false)?;
    hand(b, p(refine, 7), out, solid(c.refining)?, false, false)?;
    b.beacon(p(refine + 6, (f.offset - 13).clamp(2, 3)))?;
    let lithium = f.offset + 1;
    attach(b, c.refining, p(refine, lithium), W, None, None)?;
    hand(
        b,
        p(refine, lithium - 3),
        out,
        solid(c.refining)?,
        false,
        false,
    )?;
    b.underground(p(refine, lithium - 4), p(refine, 8), inside, 1)?;
    hand(b, p(refine - 3, lithium), W, solid_feed, false, false)?;
    b.belt(p(refine - 4, lithium), if s < 0 { S } else { E })?;
    for dx in [-5, 5] {
        b.beacon(p(refine + dx, lithium + 6))?;
    }
    let demand = c.refining.runs_s * c.refining.inputs[solid_feed];
    if demand > data().belt_rate(solid_feed) / 2. + EPS {
        return Err(format!("{} 超出共用车道能力", solid_feed));
    }
    let start = if s < 0 {
        let edge = P(0, f.mid - 13);
        b.port(edge, solid_feed, false)?;
        Pin::new(edge, E)
    } else {
        Pin::new(f.at(refine - 4, -1, lithium), S)
    };
    links.push(Link {
        from: start,
        to: Pin::new(p(refine - 4, lithium), E),
        item: solid_feed.into(),
        rate: demand / (if s < 0 { 1. } else { 2. }),
    });
    let track = f.offset + 2;
    let bend = f.supply - 4;
    hand(
        b,
        p(refine, lithium + 3),
        inside,
        solid(c.refining)?,
        true,
        false,
    )?;
    for x in refine..bend {
        b.belt(p(x, lithium + 4), E)?;
    }
    for row in track + 1..=lithium + 4 {
        b.belt(p(bend, row), inside)?;
    }
    for x in bend..f.supply {
        b.belt(p(x, track), E)?;
    }
    for j in 0..f.furnaces {
        let x = f.supply + 4 * j;
        b.machine(c.smelt, p(x, center - 1), N)?;
        hand(b, p(x, center + 1), out, solid(c.refining)?, false, false)?;
        hand(b, p(x, center - 3), out, solid(c.smelt)?, true, false)?;
        b.beacon(p(x, center + 4))?;
        if j > 0 {
            b.underground(p(x - 3, track), p(x, track), E, 1)?;
        } else {
            b.belt(p(x, track), E)?;
        }
        if j == f.furnaces - 1 {
            b.belt(p(x + 1, track), E)?;
        }
    }
    let mut arms = vec![separator - 2, separator, separator + 2];
    arms.extend((0..f.furnaces).map(|j| f.supply + 4 * j));
    arms.push(f.first + 6);
    span(b, p(0, line), &arms, trial)?;
    Ok(())
}

fn span(b: &mut Board, line: P, stops: &[i32], _trial: usize) -> Answer<()> {
    let mut x = stops[0];
    for (i, &target) in stops.iter().enumerate().skip(1) {
        while x < target {
            let room = target - x;
            // Only an intermediate mouth may be reused as a contact.
            if room <= 4 && x == stops[0] {
                b.underground(line + P(x, 0), line + P(target, 0), E, 1)?;
                x = target + 1;
            } else if room < 4 {
                b.belt(line + P(x, 0), E)?;
                x += 1;
            } else {
                let gap = room.min(10);
                b.underground(line + P(x, 0), line + P(x + gap - 1, 0), E, 1)?;
                x += gap;
            }
        }
        if i + 1 == stops.len() {
            break;
        }
    }
    Ok(())
}

/// A moving return header and its producer need not sit on the same row.
/// Reserve the actual output tile and the whole lead to the pump before
/// other fluids can use those tiles for perpendicular underground mouths.
fn join_output(b: &mut Board, inlet: P, recipe: &str, fluid: &str) -> Answer<()> {
    let mut sockets = Vec::new();
    for machine in b.entities.iter().filter(|e| e.recipe == recipe) {
        for s in crate::geometry::fluid_sockets(&machine.name, recipe, machine.d)? {
            if !s.inlet && s.fluid == fluid && s.direction == E {
                let p = machine.pos + P(s.dx, s.dy);
                if p.0 == inlet.0 {
                    sockets.push(p);
                }
            }
        }
    }
    let source = sockets
        .into_iter()
        .min_by_key(|p| p.distance(inlet))
        .ok_or("补液泵与产液口不在同一列")?;
    let direction = if source.1 < inlet.1 { N } else { S };
    for n in 0..=source.distance(inlet) {
        let q = inlet.step(direction, n);
        if b.openings.get(&q).is_some_and(|k| k != fluid) {
            return Err("补液泵连接线与其他流体相冲突".into());
        }
        b.pipe(q, fluid)?;
    }
    Ok(())
}

fn header(b: &mut Board, c: &Cycle<'_>, f: &Frame, s: i32) -> Answer<()> {
    let p = |x, y| f.at(x, s, y);
    let y = f.offset - 9;
    let center = p(f.supply - 3, y - 1);
    let (inlet, outlet) = regulator::install(b, center, E, s, c.back, Mode::TopUp, 5000)?;
    join_output(b, inlet, &c.makeup.recipe, c.back)?;
    let mut i = outlet.0;
    b.pipe(p(i, y), c.back)?;
    let end = f.first - 3;
    while end - i > 4 {
        let n = (end - i - 2).min(10);
        tube(b, p(i + 1, y), p(i + n + 1, y), E, c.back)?;
        i += n + 2;
        if i < end {
            b.pipe(p(i, y), c.back)?;
        }
    }
    for j in i + 1..end {
        b.pipe(p(j, y), c.back)?;
    }
    Ok(())
}

fn fuel(b: &mut Board, c: &Cycle<'_>, f: &Frame, trial: usize) -> Answer<()> {
    let k = c.combustible;
    let limit = f.last - 11;
    let mut stops = vec![8, 12, 13, 17]
        .into_iter()
        .map(|x| x + start::WIDTH)
        .collect::<Vec<_>>();
    stops.extend([f.supply - 12, f.supply - 8]);
    for s in [-1, 1] {
        let origin = start::WIDTH + if s > 0 { 19 } else { 20 };
        let pitch = 28 + 4 * ((trial % 3) as i32);
        let mut x = origin;
        while x < limit - 3 {
            let pos = f.at(x, s, 3);
            crate::heat::self_fueled::install(b, pos, forward(-s), 0, k, 0)?;
            stops.push(x);
            x += pitch;
        }
    }
    stops.sort_unstable();
    stops.dedup();
    stops.push(limit);
    span(b, P(0, f.mid), &stops, trial)?;
    let rate = c.fuel.runs_s * c.fuel.outputs[k];
    if rate > 120. {
        crate::recovery::install(b, P(limit, f.mid), E, -1, k, rate / 2. * 1.25)?;
        crate::recovery::absorb(b, P(limit + 1, f.mid), E, 1, k, rate / 2. * 1.25)?;
    } else {
        crate::recovery::absorb(b, P(limit, f.mid), E, 1, k, rate)?;
    }
    Ok(())
}

pub(super) fn place(
    b: &mut Board,
    c: &Cycle<'_>,
    f: &Frame,
    job: &Job,
    plan: &Plan,
    trial: usize,
) -> Answer<usize> {
    start::reserve(b, f.mid)?;
    let mut links = vec![];
    for s in [-1, 1] {
        half(b, c, f, s, &mut links, trial)?;
    }
    let fluids = plan
        .inputs_s
        .keys()
        .filter(|k| data().is_fluid(k))
        .collect::<Vec<_>>();
    for (i, k) in fluids.iter().enumerate() {
        let y = 2 + (i as i32 * 2 + 1) * (f.size().1 - 4) / (fluids.len() as i32 * 2);
        if !b.ports.iter().any(|(_, name, out)| !out && name == *k) {
            b.port(P(0, y), k, false)?;
        }
    }
    for s in [-1, 1] {
        for x in f.supply - 7..f.first - 2 {
            for t in (if x <= f.supply - 2 { 6 } else { f.offset - 9 })..=f.offset - 9 {
                b.reserved.insert(f.at(x, s, t));
            }
        }
    }
    fuel(b, c, f, trial)?;
    start::bridge(b, f.mid)?;
    let size = f.size();
    b.reserved
        .extend(rect(P(f.first - 4, 0), P(size.0, size.1)));
    for s in [-1, 1] {
        header(b, c, f, s)?;
    }
    rows::place(b, c, f, trial)?;
    let manual = [c.back, c.flow].map(|k| (k, b.pipes.remove(k).unwrap()));
    let rounds = crate::heat::negotiate(b, size, &links, job, trial, false)?;
    for (k, v) in manual {
        b.pipes.insert(k.into(), v);
    }
    b.reserved.clear();
    Ok(rounds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_either_header_keeps_the_makeup_port_connected() -> Answer<()> {
        let recipe = "fluoroketone";
        let fluid = "fluoroketone-hot";
        for delta in -3..=3 {
            let mut b = Board::default();
            let id = b.add("cryogenic-plant", P(7, 8), E, json!({}))?;
            b.entities[id].recipe = recipe.into();
            let inlet = P(10, 8 + delta);
            join_output(&mut b, inlet, recipe, fluid)?;
            let ports = [P(10, 6), P(10, 8), P(10, 10)];
            assert!(ports
                .iter()
                .any(|&p| b.get(p).is_some_and(|e| e.name == "pipe")));
            assert_eq!(b.pipes[fluid].len(), 1 + usize::from(delta % 2 != 0));
            assert!(b.get(inlet).is_some_and(|e| e.name == "pipe"));
        }
        Ok(())
    }
}
