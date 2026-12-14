//! A narrow interface puts successive supply panels along the fuel line.
//! Earlier products turn onto a separate lane pair along the outer edge.

use super::{rows::Frame, supply::Tap, *};
pub(super) mod fold;

use std::collections::BTreeSet;

fn bypass(b: &mut Board, f: &Frame, edge: i32, end: i32, product: &str) -> Answer<()> {
    let x = f.last + 5;
    let radius = f.offset + 4;
    let start = if f.buffered { f.last - 2 } else { f.last - 4 };
    for s in [-1, 1] {
        for k in start..x {
            b.belt(f.at(k, s, radius), E)?;
        }
    }
    // The bottom bank occupies the outer lane after turning north. The
    // other bank side-loads the vacant lane at its own delivery height.
    let upper = f.mid - 4;
    let lower = f.mid + 4;
    for y in edge + 1..upper {
        b.belt(P(x, y), N)?;
    }
    b.underground(P(x, lower), P(x, upper), N, 1)?;
    for y in lower + 1..=f.mid + radius {
        b.belt(P(x, y), N)?;
    }
    for i in x..end {
        b.belt(P(i, edge), E)?;
    }
    b.port(P(end, edge), product, true)?;
    Ok(())
}

fn fuel(b: &mut Board, c: &Cycle<'_>, frames: &[Frame], trial: usize) -> Answer<()> {
    let k = c.combustible;
    let mut stops = BTreeSet::new();
    let mut load = 0.;
    let rate = c.fuel.outputs[k] * c.fuel.runs_s;
    let cap = data().belt_rate(k);
    let mut begin = start::WIDTH + 8;
    let mid = frames[0].mid;
    for (i, f) in frames.iter().enumerate() {
        let base = f.supply - frames[0].supply;
        let last = i + 1 == frames.len();
        let limit = f.last - 11;
        stops.extend([8, 12, 13, 17].map(|d| base + start::WIDTH + d));
        stops.extend([f.supply - 12, f.supply - 8]);
        let stride = 28 + 4 * (trial % 3) as i32;
        for s in [-1, 1] {
            let mut x = base + start::WIDTH + if s > 0 { 19 } else { 20 };
            while x < limit - 3 {
                crate::heat::self_fueled::install(b, f.at(x, s, 3), forward(-s), 0, k, 0)?;
                stops.insert(x);
                x += stride;
            }
        }
        stops.insert(begin);
        stops.insert(limit);
        let positions = std::mem::take(&mut stops).into_iter().collect::<Vec<_>>();
        supply::span(b, P(0, mid), &positions, trial)?;
        load += rate;
        if load > cap + EPS {
            return Err("供热燃料流量超出公用带能力".into());
        }
        if !last {
            crate::recovery::install(
                b,
                P(limit, mid),
                E,
                -1,
                k,
                (load * 0.6).min(cap * 0.5),
                c.job,
            )?;
            let splitter = b.occ[&P(limit, mid)];
            b.entities[splitter].attrs = json!({});
            load *= 0.5;
            begin = limit + 1;
            for s in [-1, 1] {
                let x = f.last + if s > 0 { 1 } else { 2 };
                crate::heat::self_fueled::install(b, f.at(x, s, 3), forward(-s), 0, k, 0)?;
                stops.insert(x);
            }
        } else if load > cap * 0.5 {
            let demand = (load * 0.625).min(cap * 0.5);
            crate::recovery::install(b, P(limit, mid), E, -1, k, demand, c.job)?;
            crate::recovery::absorb(b, P(limit + 1, mid), E, 1, k, demand, c.job)?;
        } else {
            crate::recovery::absorb(b, P(limit, mid), E, 1, k, load, c.job)?;
        }
    }
    start::bridge(b, mid)
}

pub(super) fn place(
    b: &mut Board,
    c: &Cycle<'_>,
    template: &Frame,
    job: &Job,
    plan: &Plan,
    trial: usize,
) -> Answer<(P, usize)> {
    let n = template.panels;
    let mut f = template.clone();
    let edge = job.max_interface.unwrap_or(i32::MAX);
    let folded_height = 2 * (template.offset + 18) + 1;
    if n == 2 && edge >= folded_height {
        return fold::place(b, c, template, job, plan, trial);
    }
    // A work grid includes space outside both outer headers. The interface
    // constraint applies to occupied rows, checked on the finished board.
    let pad = 6.min((edge.saturating_add(3) - f.size().1) / 2);
    if pad < 2 {
        return Err("接口不足以容纳供料和输出干线".into());
    }
    f.mid += pad;
    let pitch = f.last - 1;
    let size = P(f.size().0 + pitch * (n as i32 - 1), f.size().1);
    let mut frames = Vec::new();
    let mut taps = Vec::new();
    start::reserve(b, f.mid, c.job)?;
    for i in 0..n {
        let mut part = Board::default();
        let mut local = Vec::new();
        let x = i as i32 * pitch;
        for s in [-1, 1] {
            let tap = if i == 0 && s < 0 {
                Tap::First
            } else if i + 1 == n && s > 0 {
                Tap::Last
            } else {
                Tap::Through
            };
            supply::half(&mut part, c, &f, s, &mut local, trial, tap)?;
            supply::header(&mut part, c, &f, s)?;
            rows::bank(&mut part, c, &f, s)?;
        }
        b.append(&part, P(x, 0))?;
        taps.extend(local.into_iter().map(|p| p.shift(P(x, 0))));
        let mut shifted = f.clone();
        shifted.supply += x;
        shifted.first += x;
        shifted.last += x;
        frames.push(shifted);
    }
    supply::fluids(b, plan, size.1, 0)?;
    let product = solid(c.product)?;
    for (i, f) in frames.iter().enumerate() {
        if i + 1 == n {
            rows::delivery(b, f, product)?;
        } else {
            bypass(b, f, i as i32 * 2 + 1, size.0 - 1, product)?;
        }
    }
    fuel(b, c, &frames, trial)?;
    for f in &frames {
        let edge = f.mid - f.offset - 10;
        b.reserved
            .extend(rect(P(f.first - 4, edge), P(f.last + 6, size.1 - edge)));
    }
    let links = supply::raw_links(b, c, taps)?;
    let manual = [c.back, c.flow].map(|k| (k, b.pipes.remove(k).unwrap()));
    let rounds = crate::heat::negotiate(b, size, &links, job, trial, false)?;
    for (k, v) in manual {
        b.pipes.insert(k.to_owned(), v);
    }
    b.reserved.clear();
    Ok((size, rounds))
}
