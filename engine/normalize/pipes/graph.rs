//! A corridor has two physical connections at every editable tile.
//! Machine, pump and tank sockets terminate a corridor.
use super::*;
use crate::geometry::fluid_sockets;

pub(super) fn outlets(b: &Board) -> BTreeMap<P, u8> {
    let mut faces = BTreeMap::new();
    let mut tip = |p: P, from: u8| *faces.entry(p).or_insert(0) |= 1 << ((from + 2) % 4);
    for &(p, d, _) in &b.faces {
        tip(p, d);
    }
    for e in &b.entities {
        match e.name.as_str() {
            "pump" => {
                let back = if matches!(e.d, N | W) {
                    e.pos
                } else {
                    e.pos.step(e.d, -1)
                };
                tip(back.step(e.d, -1), (e.d + 2) % 4);
                tip(back.step(e.d, 2), e.d);
            }
            "storage-tank" => {
                for q in crate::heat::regulator::sockets(e.pos, e.d) {
                    let d = match q - e.pos {
                        P(2, _) => E,
                        P(-2, _) => W,
                        P(_, 2) => S,
                        _ => N,
                    };
                    tip(q, d);
                }
            }
            _ if !e.recipe.is_empty() => {
                for s in fluid_sockets(&e.name, &e.recipe, e.d).unwrap_or_default() {
                    tip(e.pos + P(s.dx, s.dy), s.direction);
                }
            }
            _ => (),
        }
    }
    faces
}

pub(super) fn joins(e: &Entity, side: u8) -> bool {
    match e.name.as_str() {
        "pipe" | FLUID => true,
        END => e.d == side,
        name if name.ends_with("-valve") => e.d % 2 == side % 2,
        _ => false,
    }
}

pub(super) fn paths(b: &Board, pairs: &BTreeMap<P, P>, pins: &BTreeMap<P, u8>) -> Vec<Vec<P>> {
    let fixed: BTreeSet<_> = b.wires.iter().flat_map(|w| [w[0], w[2]]).collect();
    let mut nodes = BTreeMap::new();
    for (id, e) in b.entities.iter().enumerate() {
        if !matches!(e.name.as_str(), "pipe" | END)
            || e.cargo.len() != 1
            || fixed.contains(&(id + 1))
            || b.heat_clearance.contains(&e.pos)
            || (b.openings.contains_key(&e.pos) && !pins.contains_key(&e.pos))
        {
            continue;
        }
        let p = e.pos;
        let mut next =
            pairs
                .get(&p)
                .copied()
                .into_iter()
                .chain([N, E, S, W].into_iter().filter_map(|d| {
                    let q = p.step(d, 1);
                    (joins(e, d)
                        && (pins.get(&p).is_some_and(|&m| m & (1 << d) != 0)
                            || b.get(q).is_some_and(|other| joins(other, (d + 2) % 4))))
                    .then_some(q)
                }));
        if let (Some(a), Some(z), None) = (next.next(), next.next(), next.next()) {
            nodes.insert(p, [a, z]);
        }
    }
    let mut paths = Vec::new();
    let mut seen = BTreeSet::new();
    for (&start, ends) in &nodes {
        let Some(&first) = ends.iter().find(|p| !nodes.contains_key(p)) else {
            continue;
        };
        if seen.contains(&start) {
            continue;
        }
        let (mut prev, mut p) = (first, start);
        let mut path = vec![first];
        while let Some(&[a, z]) = nodes.get(&p) {
            if (a != prev && z != prev) || !seen.insert(p) {
                break;
            }
            path.push(p);
            (prev, p) = (p, if prev == a { z } else { a });
        }
        if nodes.contains_key(&p) {
            continue;
        }
        if !path[1..]
            .iter()
            .all(|&q| b.get(q).unwrap().cargo == b.get(start).unwrap().cargo)
        {
            continue;
        }
        path.push(p);
        if source(b, p) {
            path.reverse()
        }
        paths.push(path);
    }
    paths
}

// An underground mouth draws substantially more heat than a surface pipe.
// Keep this draw within the same connected heater component.
pub(super) fn heaters(b: &Board) -> BTreeMap<P, usize> {
    let mut zones = BTreeMap::new();
    for (i, e) in b.entities.iter().enumerate() {
        if e.name == TOWER {
            zones.extend(e.tiles().map(|p| (p, i)));
        }
        if e.name != HEAT || zones.contains_key(&e.pos) {
            continue;
        }
        let mut stack = vec![e.pos];
        while let Some(p) = stack.pop() {
            if zones.insert(p, i).is_some() {
                continue;
            }
            stack.extend(
                p.neighbors()
                    .into_iter()
                    .filter(|&q| b.get(q).is_some_and(|n| n.name == HEAT)),
            );
        }
    }
    zones
}
