//! Prime the shared solid-fuel belt before downstream consumers are warm.
use super::*;
use crate::heat::{ignition, self_fueled};

pub(super) const WIDTH: i32 = 13;

pub(super) fn reserve(b: &mut Board, mid: i32, job: &Job) -> Answer<()> {
    let (mut unit, last) = ignition::shared(22, job)?;
    // Only the main ends of each tee participate in global fluid routing.
    for (name, from, to, d) in [("crude-oil", -5, -8, N), ("ammoniacal-solution", -1, 8, S)] {
        unit.pipes.remove(name);
        unit.underground(P(1, from), P(1, to), d, 3)?;
        for y in [from, to] {
            unit.tag(P(1, y), name);
        }
        let terminal = P(1, to).step(d, 1);
        unit.pipe(terminal, name)?;
        unit.faces.push((terminal, d, name.into()));
    }
    let fuel = "solid-fuel";
    // The first empty burner reaches the last belt already heated by the
    // starter. Its own hot socket then warms the transfer to the main line.
    let start = last.next().0;
    self_fueled::install(&mut unit, P(start, 3), N, -1, fuel, 0)?;
    for x in start..=WIDTH + 7 {
        unit.belt(P(x, 0), E)?;
        unit.tag(P(x, 0), fuel);
        unit.add(HEAT, P(x, 1), N, json!({}))?;
    }
    b.append(&unit, P(0, mid))
}

/// Prefer a trunk beside the feed belt. A pump or two opposed inserters
/// may force a detour, but the next bank still needs a hot path
/// before the fuel in its first belt tile can move.
pub(super) fn bridge(b: &mut Board, mid: i32) -> Answer<()> {
    ignition::handover(b, mid)?;
    let mut towers = b
        .entities
        .iter()
        .filter(|a| a.name == "burner-inserter" && a.pos.step(a.d, 1).1 == mid)
        .filter_map(|a| {
            b.get(a.pos.step(a.d, -1))
                .filter(|e| e.name == TOWER)
                .map(|e| e.pos)
        })
        .collect::<Vec<_>>();
    towers.sort_unstable();
    let mut banks = Vec::<Vec<P>>::new();
    for t in towers {
        if banks.last().is_none_or(|g| t.0 - g.last().unwrap().0 >= 3) {
            banks.push(Vec::new());
        }
        banks.last_mut().unwrap().push(t);
    }
    for pair in banks.windows(2) {
        connect(b, mid, &pair[0], &pair[1])?;
    }
    Ok(())
}

fn connect(b: &mut Board, mid: i32, up: &[P], down: &[P]) -> Answer<()> {
    use std::cmp::Reverse;
    use std::collections::{BTreeMap, BTreeSet, BinaryHeap};
    let sockets = |bank: &[P]| {
        bank.iter()
            .flat_map(|&center| {
                crate::geometry::heating_sockets().map(move |(x, y, _)| center + P(x, y))
            })
            .collect::<BTreeSet<_>>()
    };
    let goals = sockets(down);
    let mut paths = BTreeMap::new();
    let mut queue = BinaryHeap::new();
    let open = |p: P| {
        p.0 >= up[0].0 - 1
            && p.0 <= down.last().unwrap().0 + 1
            && (p.1 - mid).abs() <= mid
            && !b.reserved.contains(&p)
            && !b.heat_clearance.contains(&p)
            && !b.openings.contains_key(&p)
            && b.get(p).is_none_or(|e| e.name == HEAT)
    };
    for p in sockets(up).into_iter().filter(|&p| open(p)) {
        paths.insert(p, p);
        queue.push(Reverse((0, p)));
    }
    while let Some(Reverse((cost, p))) = queue.pop() {
        if goals.contains(&p) {
            let mut q = p;
            loop {
                if b.get(q).is_none() {
                    b.add(HEAT, q, N, json!({}))?;
                }
                if paths[&q] == q {
                    break;
                }
                q = paths[&q];
            }
            return Ok(());
        }
        for q in p.neighbors() {
            if !open(q) || paths.contains_key(&q) {
                continue;
            }
            paths.insert(q, p);
            let dy = (q.1 - mid).abs();
            let penalty = if b.get(q).is_some() {
                0
            } else if dy == 1 {
                1
            } else {
                dy + 3
            };
            queue.push(Reverse((cost + penalty, q)));
        }
    }
    Err(format!(
        "供热塔间没有可用启动路径 {:?} 到 {:?}",
        up[0], down[0]
    ))
}
