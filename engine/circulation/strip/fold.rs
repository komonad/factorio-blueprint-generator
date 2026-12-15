//! Two opposing rows share a beacon strip and one cold header. Their
//! discharge belts enter the output from opposite sides.

use super::*;
use crate::fabric::Link;

pub(in crate::circulation) fn product(
    b: &mut Board,
    c: &Cycle<'_>,
    f: &Frame,
    rad: i32,
    s: i32,
) -> Answer<()> {
    let inner = f.at(0, s, rad).1;
    let outer = f.at(0, s, rad + 12).1;
    rows::aligned(b, c, f, s, inner, rows::Bank::Inner)?;
    rows::aligned(b, c, f, -s, outer, rows::Bank::Outer)?;
    let center = (inner + outer) / 2;
    let x = if f.inlet_cooling {
        f.last - 3
    } else {
        f.last + 5
    };
    // A terminal cooler leaves no room to shift the merge. A free end
    // admits one heat crossing on each lane and another after the join.
    let merge = if f.inlet_cooling { f.last + 1 } else { x };
    for d in [-1, 1] {
        for i in f.last..x {
            b.belt(P(i, center + d * 2), E)?;
        }
        let line = center + d;
        b.belt(P(x, center + d * 2), forward(-d))?;
        if x < merge {
            b.belt(P(x, line), E)?;
            b.underground(P(x + 1, line), P(merge - 1, line), E, 1)?;
        }
        b.belt(P(merge, line), forward(-d))?;
    }
    let last = f.size().0 - 2;
    b.belt(P(merge, center), E)?;
    if x < merge {
        b.underground(P(merge + 1, center), P(last, center), E, 1)?;
    } else {
        for i in merge + 1..=last {
            b.belt(P(i, center), E)?;
        }
    }
    b.port(P(f.size().0 - 1, center), solid(c.product)?, true)?;
    Ok(())
}

fn tower(
    b: &mut Board,
    c: &Cycle<'_>,
    mid: i32,
    x: i32,
    s: i32,
    stops: &mut BTreeSet<i32>,
) -> Answer<()> {
    let pos = P(x, mid + 3 * s);
    crate::heat::self_fueled::install(b, pos, forward(-s), 0, c.combustible, 0)?;
    stops.insert(x);
    Ok(())
}

fn energy(b: &mut Board, c: &Cycle<'_>, f: &Frame, pitch: i32, trial: usize) -> Answer<()> {
    let k = c.combustible;
    let rate = c.fuel.runs_s * c.fuel.outputs[k];
    let cap = data().belt_rate(k);
    let mut stops = BTreeSet::new();
    let mut begin = start::WIDTH + 8;
    let end = f.last - if f.spread_headers { 8 } else { 11 };
    let mid = f.mid;
    for i in 0..=1 {
        let d = i * pitch;
        let separator = f.supply - pitch + d;
        let limit = if i == 0 { separator + 1 } else { end };
        stops.extend([8, 12, 13, 17].map(|x| start::WIDTH + d + x));
        stops.extend([separator - 12, separator - 8]);
        for s in [-1, 1] {
            let x = start::WIDTH + d + if s > 0 { 19 } else { 20 };
            tower(b, c, mid, x, s, &mut stops)?;
        }
        if i > 0 {
            // Pair the tower pitch with the 12-tile fluid repeat, keeping
            // the transfer arms and the recovery pair off the pipe tees.
            let (mut x, interval) = if f.spread_headers {
                (f.first - 9 + (trial / 3 % 3) as i32, 24)
            } else {
                (separator + 5, 22 + (trial % 3) as i32 * 3)
            };
            while x < end - 5 {
                for s in [-1, 1] {
                    tower(b, c, mid, x + i32::from(s < 0), s, &mut stops)?;
                }
                x += interval;
            }
        }
        stops.extend([begin, limit]);
        supply::span(
            b,
            P(0, mid),
            &std::mem::take(&mut stops).into_iter().collect::<Vec<_>>(),
            trial,
        )?;
        if i == 0 {
            crate::recovery::install(
                b,
                P(limit, mid),
                E,
                -1,
                k,
                (rate * 0.625).min(cap / 2.),
                c.job,
            )?;
            b.entities[b.occ[&P(limit, mid)]].attrs = json!({});
            tower(b, c, mid, limit + 5, 1, &mut stops)?;
            begin = limit + 1;
        } else {
            let remaining = rate * 1.5;
            if remaining > cap + EPS {
                return Err("供热公用带剩余流量过大".into());
            }
            let load = (remaining * 0.625).min(cap / 2.);
            crate::recovery::install(b, P(limit, mid), E, -1, k, load, c.job)?;
            crate::recovery::absorb(b, P(limit + 1, mid), E, 1, k, load, c.job)?;
        }
    }
    start::bridge(b, mid)
}

fn dimensions(c: &Cycle<'_>, template: &Frame, trial: usize) -> (Frame, i32) {
    let mut f = template.clone();
    let rad = f.offset - 3;
    f.spread_headers = trial / 6 % 3 != 2;
    let p = c.product;
    // Shifted outer beacons reach alternating pairs of machines. Spreading
    // the header restores the fifth beacon on every second machine.
    let low = if f.spread_headers { 5 } else { 4 };
    let pair_capacity = p.capacity(5) + p.capacity(low);
    let missing = if f.buffered {
        p.capacity(low) - p.capacity(low - 1)
    } else {
        0.
    };
    let pairs = ((p.runs_s * 0.5 + missing - EPS) / pair_capacity).ceil() as i32;
    f.count = f.count.max(2 * pairs);
    f.last = f.first + 6 * (f.count + 1);
    f.mid = rad + if f.spread_headers { 22 } else { 21 };
    (f, rad)
}

pub(super) fn place(
    b: &mut Board,
    c: &Cycle<'_>,
    template: &Frame,
    job: &Job,
    plan: &Plan,
    trial: usize,
) -> Answer<(P, usize)> {
    let (mut f, rad) = dimensions(c, template, trial);
    let pitch = f.supply - 2;
    start::reserve(b, f.mid, c.job)?;
    let mut taps = Vec::new();
    let mut feeds = Vec::new();
    let mut returns = Vec::new();
    for i in 0..=1 {
        let dx = P(i * pitch, 0);
        let mut part = Board::default();
        let mut local = Vec::new();
        for s in [-1, 1] {
            let mut q = f.clone();
            q.first = q.supply + 4 * q.furnaces - 8;
            let tap = if i == 0 && s < 0 {
                Tap::First
            } else if i == 1 && s > 0 {
                Tap::Last
            } else {
                Tap::Through
            };
            supply::half(&mut part, c, &q, s, &mut local, trial, tap)?;
            let x = q.supply + 4 * q.furnaces - 3;
            feeds.push((q.at(x, s, q.offset - 4) + dx, i, s));
            q.first = q.supply + 6;
            supply::header(&mut part, c, &q, s)?;
            returns.push(q.at(q.supply + 2, s, q.offset - 9) + dx);
        }
        b.append(&part, dx)?;
        taps.extend(local.into_iter().map(|p| p.shift(dx)));
    }
    f.supply += pitch;
    f.first += pitch + 8;
    f.last += pitch + 8;
    let size = f.size();
    supply::fluids(b, plan, template.size().1, f.mid - template.mid)?;
    for s in [-1, 1] {
        product(b, c, &f, rad, s)?;
    }
    energy(b, c, &f, pitch, trial)?;
    let mut links = supply::raw_links(b, c, taps)?;
    let item = solid(c.split)?;
    for (p, i, s) in feeds {
        let line = if i == 0 { rad + 16 } else { rad - 4 };
        let h = if i == 0 { rad + 18 } else { rad - 6 };
        let x = f.first - 7;
        for u in x..f.first + 6 {
            b.belt(f.at(u, s, line), E)?;
        }
        for u in x..f.first - 3 {
            b.pipe(f.at(u, s, h), c.back)?;
        }
        returns.push(f.at(x, s, h));
        links.push(Link {
            from: Pin::new(p, E),
            to: Pin::new(f.at(x, s, line), E),
            item: item.to_owned(),
            rate: c.product.runs_s * c.product.inputs[item] / 2.,
        });
    }
    // Route only the return manifolds together. The paired rows already
    // include their complete cold loops and all intermediate return taps.
    let hot = b.pipes.insert(c.back.to_owned(), returns).unwrap();
    let cold = b.pipes.remove(c.flow).unwrap();
    b.reserved.extend(rect(P(f.first - 6, 0), size));
    let rounds = crate::heat::negotiate(b, size, &links, job, trial, false)?;
    let active = b.pipes.get_mut(c.back).unwrap();
    active.extend(hot);
    active.sort_unstable();
    active.dedup();
    b.pipes.insert(c.flow.to_owned(), cold);
    b.reserved.clear();
    Ok((size, rounds))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_headers_retain_each_lane_and_the_terminal_drop() -> Answer<()> {
        let job = Job::parse(include_str!("../../../examples/planet-aquilo-narrow.json"))?;
        let mut plan = crate::plan::for_layout(&job)?;
        let panels = rows::partitions(&Cycle::match_graph(&plan, &job).unwrap())?;
        assert_eq!(panels, 2);
        for op in &mut plan.processes {
            op.runs_s /= panels as f64;
        }
        let cycle = Cycle::match_graph(&plan, &job).unwrap();
        let template = Frame::new(&cycle, 1, &job, panels)?;
        let mut counts = Vec::new();
        for trial in [1, 13] {
            let (f, rad) = dimensions(&cycle, &template, trial);
            assert!(f.buffered);
            counts.push(f.count);
            let mut b = Board::default();
            for s in [-1, 1] {
                product(&mut b, &cycle, &f, rad, s)?;
                let y = f.mid + s * (rad + 6);
                let port = P(f.size().0 - 1, y);
                assert_eq!(b.get(port).unwrap().name, LOAD);
                let shared = b
                    .entities
                    .iter()
                    .filter(|e| e.name == BEACON && e.pos.1 == y)
                    .count();
                assert_eq!(shared, (f.count + 1) as usize);
                for (center, outward) in [(y - 6, 1), (y + 6, -1)] {
                    let capacity = (1..=f.count)
                        .map(|j| {
                            let pos = P(f.first + 6 * j, center);
                            assert_eq!(b.get(pos).unwrap().recipe, cycle.product.recipe);
                            cycle.product.capacity(reach(&b, pos, 5))
                        })
                        .sum::<f64>();
                    assert!(capacity + EPS >= cycle.product.runs_s / 2.);
                    let drop = P(f.last - 10, center + 4 * outward);
                    assert_eq!(b.get(drop.step(forward(-outward), 1)).unwrap().name, STACK);
                    let side = drop.step(E, 1).step(forward(outward), 1);
                    assert_eq!(b.get(side).unwrap().d, forward(-outward));
                }
            }
            assert_eq!(b.ports.len(), 2);
            assert!(b.tunnels.iter().all(|t| t.a.distance(t.b) <= 10));
        }
        assert!(counts[0] < counts[1]);
        Ok(())
    }
}
