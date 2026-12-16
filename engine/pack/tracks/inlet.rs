//! Solve the inlet in a narrow cut perpendicular to the pickup belts.
//! A trunk is a vertical run between tap rows. Two materials can join a
//! pickup belt by approaching a turn from opposite sides.

use crate::board::*;
use crate::catalog::Rates;
use crate::plan::Answer;
use serde_json::json;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug)]
struct Fork {
    column: i32,
    split: i32,
    source: i32,
}

fn forks(x: i32, lo: i32, hi: i32) -> impl Iterator<Item = Fork> {
    (lo + 1..hi - 1).flat_map(move |split| {
        [split, split + 1].map(|source| Fork {
            column: x,
            split,
            source,
        })
    })
}

fn draw(b: &mut Board, p: P, dir: u8, item: &str) -> Answer<()> {
    b.belt(p, dir)?;
    b.tag(p, item);
    Ok(())
}

fn fan(
    b: &mut Board,
    fork: Fork,
    item: &str,
    ends: [i32; 2],
    join: i32,
    under: Option<i32>,
) -> Answer<()> {
    let Fork {
        column: x,
        split,
        source,
    } = fork;
    b.port(P(0, source), item, false)?;
    for i in 1..x - 1 {
        draw(b, P(i, source), E, item)?;
    }
    let anchor = P(x - 1, split + 1);
    b.add("turbo-splitter", anchor, E, json!({}))?;
    b.tag(anchor, item);
    let side = if x < join { E } else { W };
    for (start, dir, y) in [(split, N, ends[0]), (split + 1, S, ends[1])] {
        for i in 0..(start - y).abs() {
            let p = P(x, start).step(dir, i);
            if let Some(cross) = under {
                if p.step(dir, 1).1 == cross {
                    let z = p.step(dir, 2);
                    b.underground(p, z, dir, 1)?;
                    b.tag(p, item);
                    b.tag(z, item);
                    continue;
                }
                if (p.1 - cross).abs() <= 1 {
                    continue;
                }
            }
            draw(b, p, dir, item)?;
        }
        for i in 0..(x - join).abs() {
            draw(b, P(x, y).step(side, i), side, item)?;
        }
    }
    Ok(())
}

fn pair(b: &mut Board, feeds: &BTreeMap<i32, Rates>, variant: usize) -> Answer<i32> {
    let (&a, items) = feeds.first_key_value().unwrap();
    let (&z, _) = feeds.last_key_value().unwrap();
    let mut names = items.keys().collect::<Vec<_>>();
    names.sort_by(|k, l| items[*l].total_cmp(&items[*k]));
    if names.len() == 1 {
        let fork = forks(3, a, z)
            .min_by_key(|f| (2 * f.split + 1 - a - z).abs())
            .ok_or("进料带间距不足")?;
        fan(b, fork, names[0], [a, z], fork.column + 1, None)?;
        return Ok(fork.column);
    }
    if variant % 2 == 1 {
        names.swap(0, 1);
    }
    let mut choices = Vec::new();
    // The second inlet must pass the first trunk. Its two neighboring
    // tiles belong to a straight run, not to a bend or splitter discharge.
    for delta in 1..=(z - a) / 2 {
        let lo = a + delta;
        let hi = z - delta;
        for first in forks(3, lo, hi) {
            for second in forks(5, lo, hi) {
                let y = second.source;
                if y - lo < 2
                    || hi - y < 2
                    || (first.split..=first.split + 1).any(|p| (y - p).abs() < 2)
                {
                    continue;
                }
                let centered =
                    (2 * first.split + 1 - a - z).abs() + (2 * second.split + 1 - a - z).abs();
                let alignment = (first.source + y - a - z).abs();
                choices.push((
                    (delta, centered, alignment, (first.source - y).abs()),
                    first,
                    second,
                ));
            }
        }
    }
    choices.sort_by_key(|c| c.0);
    let &((delta, ..), left, right) = choices
        .get((variant / 2) % choices.len().max(1))
        .ok_or("进料支路缺少过线空间")?;
    let join = (left.column + right.column) / 2;
    let ends = [a + delta, z - delta];
    fan(b, left, names[0], ends, join, Some(right.source))?;
    fan(b, right, names[1], ends, join, None)?;
    for (y, d) in [(a, S), (z, N)] {
        for i in 0..=delta {
            let p = P(join, y).step(d, i);
            b.belt(p, if i == 0 { E } else { d ^ 2 })?;
            for k in &names {
                b.tag(p, k);
            }
        }
        super::link(b, P(join + 1, y), right.column, items)?;
    }
    Ok(right.column)
}

pub(super) fn connect(
    b: &mut Board,
    feeds: &BTreeMap<i32, Rates>,
    height: i32,
    variant: usize,
) -> Answer<i32> {
    if feeds.len() == 2 {
        return pair(b, feeds, variant);
    }
    let (&y, items) = feeds.first_key_value().unwrap();
    let names = items.keys().collect::<Vec<_>>();
    if names.len() == 1 {
        b.port(P(0, y), names[0], false)?;
        draw(b, P(1, y), E, names[0])?;
        return Ok(1);
    }
    if y > 0 && y < height - 1 {
        for (k, d) in names.iter().zip([S, N]) {
            let p = P(1, y).step(d, -1);
            b.port(P(0, p.1), k, false)?;
            draw(b, p, d, k)?;
        }
        super::link(b, P(1, y), 1, items)?;
        return Ok(1);
    }
    let d = if y == 0 { N } else { S };
    let p = P(2, y).step(d, -1);
    b.port(P(0, p.1), names[0], false)?;
    draw(b, p.step(W, 1), E, names[0])?;
    let other = p.step(d, -1);
    b.port(P(0, other.1), names[1], false)?;
    for x in 1..=other.0 {
        draw(b, P(x, other.1), E, names[1])?;
    }
    draw(b, other.step(E, 1), d, names[1])?;
    draw(b, p.step(E, 1), W, names[1])?;
    b.belt(p, d)?;
    for name in names {
        b.tag(p, name);
    }
    super::link(b, P(p.0, y), p.0 + 1, items)?;
    Ok(p.0 + 1)
}
