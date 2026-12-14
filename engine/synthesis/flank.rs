//! Face two rows of consumers into one line of fluid-fed producers.
use super::clusters::{
    arm, belt, direct, discharge, discharge_count, pickup_count, single, solid_inputs, unit,
};
use super::sharing::centered;
use super::{needs, provider, Block};
use crate::board::*;
use crate::catalog::data;
use crate::plan::{Plan, EPS};
use serde_json::json;

struct Pair<'a> {
    output: usize,
    upstream: usize,
    direct: &'a str,
    feeds: Vec<(&'a str, f64)>,
    side: i32,
    count: i32,
    craft: f64,
    volume: f64,
}

fn shape<'a>(plan: &'a Plan, item: &str, rates: &[f64], trial: usize) -> Option<Pair<'a>> {
    let &[rate, ..] = rates else { return None };
    if !(1..=2).contains(&rates.len())
        || rates
            .iter()
            .any(|q| !q.is_finite() || *q <= 0. || (*q - rate).abs() > EPS)
        || rate > data().belt_rate(item) / 2. + EPS
    {
        return None;
    }
    let output = provider(plan, item)?;
    let root = &plan.processes[output];
    let side = data().machines[&root.machine].size;
    let mut ingredients = solid_inputs(root).collect::<Vec<_>>();
    if !(3..=4).contains(&side)
        || !(2..=3).contains(&ingredients.len())
        || ingredients.len() != root.inputs.len()
        || root.outputs.len() != 1
        || data().is_fluid(item)
    {
        return None;
    }
    let total = needs(plan, output, item, rate);
    let count = (total * 1.06 / root.capacity(8)).ceil() as i32;
    if !(2..=5).contains(&count) || rates.len() != 1 + (count as usize % 2) {
        return None;
    }
    let craft = total / count as f64;
    ingredients.sort_by(|a, b| root.inputs[*b].total_cmp(&root.inputs[*a]));
    let candidates = ingredients
        .iter()
        .filter_map(|&k| {
            let j = single(plan, k, 5)?;
            let source = &plan.processes[j];
            if source.machine != "foundry"
                || source.inputs.is_empty()
                || solid_inputs(source).next().is_some()
            {
                return None;
            }
            let volume = craft * root.inputs[k];
            if volume * (count as f64) < 0.65 * data().belt_rate(k) / 2.
                || needs(plan, j, k, 2. * volume) * 1.06 > source.capacity(8)
            {
                return None;
            }
            let feeds = ingredients
                .iter()
                .filter(|name| **name != k)
                .map(|&name| (name, total * root.inputs[name]))
                .collect::<Vec<_>>();
            if feeds
                .iter()
                .any(|(name, q)| *q > data().belt_rate(name) / feeds.len() as f64 + EPS)
            {
                return None;
            }
            Some(Pair {
                output,
                upstream: j,
                direct: k,
                feeds,
                side,
                count,
                craft,
                volume,
            })
        })
        .collect::<Vec<_>>();
    let i = trial.checked_rem(candidates.len())?;
    candidates.into_iter().nth(i)
}

pub(super) fn combine(plan: &Plan, item: &str, rates: &[f64], trial: usize) -> Option<Block> {
    let Pair {
        output,
        upstream,
        direct: part,
        feeds,
        side,
        count,
        craft,
        volume,
    } = shape(plan, item, rates, trial)?;
    let mut block = Block::new("flank", output);
    let pitch = side * 2 + 7;
    let pairs = count * rates.len() as i32 / 2;
    let top = 4 - side;
    let mut spans = Vec::new();
    for i in 0..pairs {
        let x = i * pitch + side + 3;
        unit(
            &mut block,
            plan,
            upstream,
            P(x, 2),
            S,
            needs(plan, upstream, part, 2. * volume),
        )?;
        for sign in [-1, 1] {
            let lo = if sign < 0 { x - 3 - side } else { x + 4 };
            let cx = lo + side / 2;
            unit(&mut block, plan, output, P(cx, top + side / 2), N, craft)?;
            let points = centered(top, 4, 2)
                .into_iter()
                .map(|y| P(x + sign * 3, y))
                .collect::<Vec<_>>();
            direct(
                &mut block.cell.board,
                &points,
                if sign < 0 { W } else { E },
                part,
                volume,
            )?;
            spans.push((lo, cx));
        }
    }
    let names = feeds.iter().map(|&(name, _)| name).collect::<Vec<_>>();
    let mixed = feeds.len() == 2;
    let pickups = pickup_count(&feeds, count as f64);
    let y = top - 2;
    for (i, (group, &q)) in spans.chunks(count as usize).zip(rates).enumerate() {
        let incoming = if i == 0 { E } else { W };
        let outgoing = if i == 0 && rates.len() == 2 { W } else { E };
        let first = group.first()?.0;
        let last = group.last()?.0 + side - 1;
        let start = if incoming == E { first } else { last };
        // Opposite side feeds share an input tile, with an empty hand
        // position in front of it so both approach directions stay open.
        for (&(name, rate), d) in feeds.iter().zip([S, N]) {
            block.inlet(
                name,
                rate,
                Pin::new(P(start, y), if mixed { d } else { incoming }),
                !mixed && rate > 110.,
            );
        }
        let b = &mut block.cell.board;
        let drops = discharge_count(item, q / count as f64);
        for (j, &(lo, cx)) in group.iter().enumerate() {
            let pads = centered(lo, lo + side, cx);
            let pick = pads
                .iter()
                .copied()
                .filter(|&u| !mixed || u != start)
                .collect::<Vec<_>>();
            for &px in pick.get(..pickups)? {
                arm(b, P(px, y + 1), S, BULK, &names)?;
            }
            for &px in pads.get(..drops)? {
                discharge(b, P(px, 4), S, item, q / count as f64 / drops as f64)?;
            }
            for u in lo..lo + side {
                let p = P(u, y);
                b.belt(p, incoming).ok()?;
                for k in &names {
                    b.tag(p, k);
                }
            }
            if j > 0 {
                let a = group[j - 1].0 + side;
                if lo - a == 7 {
                    let (entry, exit) = if incoming == E {
                        (a, lo - 1)
                    } else {
                        (lo - 1, a)
                    };
                    b.underground(P(entry, y), P(exit, y), incoming, 1).ok()?;
                    for at in [entry, exit] {
                        for k in &names {
                            b.tag(P(at, y), k);
                        }
                    }
                }
            }
        }
        b.reserved
            .insert(P(if incoming == E { last + 1 } else { first - 1 }, y));
        for x in first..=last {
            belt(b, P(x, 5), outgoing, item)?;
        }
        block.outlet(
            item,
            q,
            Pin::new(P(if outgoing == E { last } else { first }, 5), outgoing),
        );
    }
    block.details = json!({"item":item,"count":spans.len(),"chain":[part],"rate":rates.iter().sum::<f64>(),"flanks":pairs,"tracks":[names]});
    block.finish().ok()
}
