//! Place the separators and direct recycling loops in the free space between
//! ignition and refining. Ports, outgoing belt starts and fluid stubs must fit
//! along with each footprint before the global router takes over.

use super::*;
use std::collections::BinaryHeap;

struct Piece {
    board: Board,
    output: Option<Pin>,
}

fn separator(c: &Cycle<'_>, d: u8, flow: u8, side: i32) -> Answer<Piece> {
    let mut board = Board::default();
    let item = solid(c.split)?;
    attach(&mut board, c.split, P(0, 0), d, None, None)?;
    if c.split.beacons {
        board.beacon(P(reach_radius(dimensions(&c.split.machine, d).0) * side, 0))?;
    }
    let edge = contact(c.split) - 2;
    let drops = [-edge, 0, edge];
    let row = P(0, 0).step(flow, -contact(c.split));
    for dx in drops {
        hand(
            &mut board,
            (row + P(dx, 0)).step(flow, 1),
            flow,
            item,
            true,
            false,
        )?;
    }
    supply::span(&mut board, row, &drops, 0)?;
    let end = row + P(edge, 0);
    board.belt(end, E)?;
    Ok(Piece {
        board,
        output: Some(Pin::new(end, E)),
    })
}

fn loopbacks(c: &Cycle<'_>, d: u8, face: u8, centered: bool) -> Answer<Vec<Piece>> {
    let mut board = Board::default();
    attach(&mut board, c.fuel, P(0, 0), d, Some(c.exhaust), None)?;
    let rate = c.fuel.runs_s * c.fuel.outputs[c.combustible] / 2.;
    let mut units = crate::recovery::direct(
        &board,
        P(0, 0),
        face,
        (face + 3) % 4,
        c.combustible,
        rate,
        c.job,
    )?;
    if centered {
        // One centered attachment per lateral direction gives each fluid
        // interface a turn before sliding individual hands along the edge.
        let mut compact = Vec::new();
        for along in [(face + 1) % 4, (face + 3) % 4] {
            let axis = |p: P| match along {
                N => -p.1,
                E => p.0,
                S => p.1,
                _ => -p.0,
            };
            let best = units
                .iter()
                .filter_map(|b| {
                    let a = b.entities.iter().find(|e| e.name == "recycler")?;
                    if a.d != along {
                        return None;
                    }
                    let mut offset = 0;
                    let mut count = 0;
                    for hand in b.entities.iter().filter(|e| e.name == BULK) {
                        offset += 2 * axis(hand.pos);
                        count += 1;
                    }
                    let center = axis(P(2 * a.pos.0 - 1, 2 * a.pos.1 - 1));
                    let delta = count * center - offset;
                    Some(((offset.abs(), offset < 0, delta.abs(), delta < 0), b))
                })
                .min_by_key(|v| v.0);
            if let Some((_, b)) = best {
                compact.push(b.clone());
            }
        }
        units = compact;
    }
    Ok(units
        .into_iter()
        .map(|board| Piece {
            board,
            output: None,
        })
        .collect())
}

fn clearance(b: &Board) -> impl Iterator<Item = P> + '_ {
    b.faces
        .iter()
        .map(|(p, d, _)| p.step(*d, 1))
        .filter(|p| !b.occ.contains_key(p))
}

/// A lead between east-facing pins changes direction twice on a row change.
/// The remaining terms estimate distance to existing fluid connections.
fn price(b: &Board, part: &Piece, origin: P, to: Option<Pin>) -> Option<i32> {
    let mut cost = 0;
    if let (Some(pin), Some(end)) = (part.output, to) {
        let pos = origin + pin.p;
        if pos.0 > end.p.0 - 3 {
            return None;
        }
        cost += 4 * pos.distance(end.p) + 12 * i32::from(pos.1 != end.p.1);
    }
    for (item, points) in &part.board.pipes {
        for &p in points {
            let pos = origin + p;
            cost += b
                .pipes
                .get(item)
                .into_iter()
                .flatten()
                .map(|q| pos.distance(*q))
                .min()
                .unwrap_or(pos.0);
        }
    }
    Some(cost)
}

fn fit(
    b: &mut Board,
    pieces: &[Piece],
    clip: (P, P),
    to: Option<Pin>,
    rank: usize,
    guard: &mut Vec<P>,
    excluded: &mut BTreeSet<P>,
) -> Answer<Option<Pin>> {
    let (lo, hi) = clip;
    let size = hi - lo;
    let mut busy = vec![false; size.area() as usize];
    for p in b
        .occ
        .keys()
        .copied()
        .chain(guard.iter().copied())
        .chain(clearance(b))
    {
        let q = p - lo;
        if q.inside(size) {
            busy[q.index(size.0)] = true;
        }
    }
    let mut best = BinaryHeap::new();
    for (id, part) in pieces.iter().enumerate() {
        let mut footprint = Vec::from_iter(
            part.board
                .occ
                .keys()
                .copied()
                .chain(clearance(&part.board))
                .chain(part.output.map(Pin::next)),
        );
        let low = footprint
            .iter()
            .fold(P(0, 0), |a, b| P(a.0.min(b.0), a.1.min(b.1)));
        let high = footprint
            .iter()
            .fold(P(0, 0), |a, b| P(a.0.max(b.0), a.1.max(b.1)));
        footprint.sort_by_key(|p| p.distance(P(0, 0)));
        for target in rect(lo - low, hi - high) {
            if to.is_none() && excluded.contains(&target) {
                continue;
            }
            if footprint
                .iter()
                .any(|&p| busy[(target + p - lo).index(size.0)])
            {
                continue;
            }
            if let Some(cost) = price(b, part, target, to) {
                best.push((cost, id, target));
                if best.len() > rank + 1 {
                    best.pop();
                }
            }
        }
    }
    let (_, id, target) = best.pop().ok_or("供料区缺少可用的生产单元位置")?;
    if to.is_none() {
        excluded.insert(target);
    }
    let part = &pieces[id];
    b.append(&part.board, target)?;
    let output = part.output.map(|t| t.shift(target));
    guard.extend(output.map(Pin::next));
    Ok(output)
}

pub(super) fn fill(
    b: &mut Board,
    c: &Cycle<'_>,
    l: &Layout,
    taps: &[Pin],
    trial: usize,
    excluded: &mut BTreeSet<P>,
) -> Answer<Vec<Link>> {
    let f = &l.f;
    let mut links = Vec::new();
    let mut guard = taps.iter().map(|pin| pin.before()).collect::<Vec<_>>();
    let centered = excluded.is_empty() && trial.is_multiple_of(2);
    let mut loops = Vec::new();
    let mut error = String::new();
    for d in 0..4 {
        for face in 0..4 {
            match loopbacks(c, d, face, centered) {
                Ok(units) => loops.extend(units),
                Err(e) => error = e,
            }
        }
    }
    if loops.is_empty() {
        return Err(error);
    }
    let item = solid(c.split)?;
    let rate = c.split.runs_s * c.split.outputs[item] / 2.;
    // A mirrored beacon gives two nearby placements for each separator.
    // Keep both belt turns and recycler orientations in the search.
    let loop_rank = 2 * (trial % 3);
    for s in [-1, 1] {
        let clip = if s < 0 {
            (P(2, 1), P(f.supply, f.mid))
        } else {
            (P(2, f.mid + 1), P(f.supply, 2 * f.mid))
        };
        let leads = [-1, 1].map(|side| l.feeder(s, side));
        guard.extend(leads.map(Pin::before));
        let mut order = [1, 0];
        if (trial / 8) % 2 == 1 {
            order.reverse();
        }
        for i in order {
            let side = [-1, 1][i];
            let mut parts = Vec::new();
            for d in [W, E] {
                for mount in [-1, 1] {
                    if let Ok(unit) = separator(c, d, forward(side * s), mount) {
                        parts.push(unit);
                    }
                }
            }
            let to = leads[i];
            // Staggered donors narrow the clearance by the return header.
            // Include both mirrors of each inlet in the ranked placements.
            let feeder_rank = if l.donor[0] - l.donor[1] < dimensions(&c.fuel.machine, N).0 {
                trial % parts.len().max(1)
            } else {
                2 * (trial % 2)
            };
            let from = fit(b, &parts, clip, Some(to), feeder_rank, &mut guard, excluded)?
                .ok_or("分解单元缺少固体输出")?;
            links.push(Link {
                from,
                to,
                item: item.into(),
                rate,
            });
        }
        fit(b, &loops, clip, None, loop_rank, &mut guard, excluded)?;
    }
    Ok(links)
}
