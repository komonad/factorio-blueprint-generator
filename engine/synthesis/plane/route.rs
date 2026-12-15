//! Join compatible pickup windows and collect outputs in series. A continuous belt preserves lane
//! identity; its cumulative load determines whether an express crossing fits.
use super::ports::Run;
use super::*;
use crate::fabric::{self, Link};

fn gap(from: Pin, to: Pin) -> i32 {
    from.next().distance(to.before()) + i32::from(from.d != to.d)
}

fn sequence(ends: &[Run]) -> Vec<usize> {
    let mut best = None;
    for first in 0..ends.len() {
        let mut unused = (0..ends.len()).filter(|&x| x != first).collect::<Vec<_>>();
        let mut path = vec![first];
        let mut cost = 0;
        let mut last = ends[first].window.tail;
        while !unused.is_empty() {
            let (i, price) = unused
                .iter()
                .enumerate()
                .map(|(i, &j)| (i, gap(last, ends[j].window.head)))
                .min_by_key(|v| v.1)
                .unwrap();
            let j = unused.swap_remove(i);
            path.push(j);
            cost += price;
            last = ends[j].window.tail;
        }
        cost += i32::from(last.d != E);
        if best.as_ref().is_none_or(|(old, _)| cost < *old) {
            best = Some((cost, path));
        }
    }
    best.map_or_else(Vec::new, |(_, p)| p)
}

fn route(b: &mut Block, links: &mut [Link], variant: usize, joined: bool) -> Option<()> {
    if links.is_empty() {
        return Some(());
    }
    let board = &mut b.cell.board;
    let (lo, hi) = board.bounds();
    let border = P(4, 3);
    let delta = border - lo;
    let size = hi - lo + border + border;
    let mut grid = Board::default();
    grid.append(board, delta).ok()?;
    let reserved = grid.reserved.clone();
    for f in &b.cell.inputs {
        grid.reserved.insert(f.pin.before() + delta);
    }
    for f in &b.cell.outputs {
        grid.reserved.insert(f.pin.next() + delta);
    }
    for l in links.iter_mut() {
        l.from = l.from.shift(delta);
        l.to = l.to.shift(delta);
    }
    // Through feeds may close the last free face of a fluid socket. Extend
    // every fluid to the perimeter while solving the belts, then release the
    // provisional pipes for global routing and shared trunks.
    if joined && !grid.pipes.is_empty() {
        let n = grid.pipes.len() as i32;
        if size.1 < 2 * n {
            return None;
        }
        let end = grid.entities.len();
        let ports = grid.terminals.clone();
        let liquids = grid.pipes.clone();
        for (i, name) in liquids.keys().enumerate() {
            let y = (2 * i as i32 + 1) * size.1 / (2 * n);
            grid.pipe(P(0, y), name).ok()?;
        }
        fabric::route(&mut grid, size, links, variant as u32).ok()?;
        let temporary = grid.entities[end..]
            .iter()
            .filter(|e| matches!(e.name.as_str(), "pipe" | "pipe-to-ground"))
            .map(|e| e.pos)
            .collect();
        grid.remove_unwired(&temporary);
        grid.tunnels.retain(|t| !temporary.contains(&t.a));
        grid.terminals = ports;
        grid.pipes = liquids;
    } else {
        let liquids = std::mem::take(&mut grid.pipes);
        let openings = std::mem::take(&mut grid.openings);
        fabric::route(&mut grid, size, links, variant as u32).ok()?;
        grid.pipes = liquids;
        grid.openings = openings;
    }
    grid.reserved = reserved;
    let mut result = Board::default();
    result.append(&grid, P(-delta.0, -delta.1)).ok()?;
    *board = result;
    Some(())
}

/// Joining nearby pickup windows lets machines on a common output draw
/// different shares as their beacon speeds vary. Paired side loads require
/// both lanes and always retain their separate external approaches.
fn chains(board: &Board, feeds: &[Run], blocked: &BTreeSet<P>, limit: f64) -> Vec<Vec<usize>> {
    let mut paths = (0..feeds.len()).map(|i| vec![i]).collect::<Vec<_>>();
    if limit <= 0. {
        return paths;
    }
    let mut edges = Vec::new();
    for (i, f) in feeds.iter().enumerate() {
        let exit = f.window.tail.next();
        if f.paired.is_some()
            || board.get(exit).is_some()
            || blocked.contains(&exit)
            || board.reserved.contains(&exit)
        {
            continue;
        }
        for (j, g) in feeds.iter().enumerate() {
            if i != j && g.paired.is_none() && f.item == g.item {
                edges.push((gap(f.window.tail, g.window.head), i, j));
            }
        }
    }
    edges.sort_unstable();
    for (_, i, j) in edges {
        let Some(a) = paths.iter().position(|p| p.last() == Some(&i)) else {
            continue;
        };
        let Some(b) = paths.iter().position(|p| p.first() == Some(&j)) else {
            continue;
        };
        if a == b {
            continue;
        }
        let load = paths[a]
            .iter()
            .chain(&paths[b])
            .map(|&k| feeds[k].rate)
            .sum::<f64>();
        if load > limit.min(data().belt_rate(feeds[i].item)) + EPS {
            continue;
        }
        let next = std::mem::take(&mut paths[b]);
        paths[a].extend(next);
    }
    paths.retain(|p| !p.is_empty());
    paths
}

pub(super) fn connect(
    mut block: Block,
    plan: &Plan,
    runs: Vec<Run>,
    variant: usize,
    limit: f64,
) -> Option<(Block, usize)> {
    let (outlets, inputs): (Vec<_>, Vec<_>) = runs.into_iter().partition(|r| r.output);
    let mut approaches = BTreeSet::new();
    for r in &inputs {
        let h = r.window.head;
        if let Some((item, rate)) = r.paired {
            for (k, q, dir) in [(r.item, r.rate, (h.d + 1) % 4), (item, rate, (h.d + 3) % 4)] {
                let pin = Pin::new(h.before(), dir);
                approaches.insert(pin.before());
                block.inlet(k, q, pin, false);
            }
        } else {
            approaches.insert(h.before());
        }
    }
    for r in &outlets {
        approaches.extend([r.window.head.before(), r.window.tail.next()]);
    }
    let finish = |mut block: Block, paths: &[Vec<usize>]| {
        link_paths(&mut block, &inputs, &outlets, paths, &approaches, variant)?;
        let cell = block.finish().ok()?;
        let towers = contact::coverage(&cell, plan)?;
        Some((cell, towers))
    };
    let paths = chains(&block.cell.board, &inputs, &approaches, limit);
    if paths.len() < inputs.len() {
        if let Some(result) = finish(block.clone(), &paths) {
            return Some(result);
        }
        // Reserving every trunk can consume the beacon sites needed by a
        // different branch. Test the busiest material and its complement.
        if let Some(major) = busiest(&paths, &inputs) {
            for retain in [true, false] {
                let mut partial = Vec::new();
                for path in &paths {
                    if (inputs[path[0]].item == major) == retain {
                        partial.push(path.clone());
                    } else {
                        partial.extend(path.iter().map(|&i| vec![i]));
                    }
                }
                if let Some(result) = finish(block.clone(), &partial) {
                    return Some(result);
                }
            }
        }
    }
    let separate = (0..inputs.len()).map(|i| vec![i]).collect::<Vec<_>>();
    finish(block, &separate)
}

fn busiest<'a>(paths: &[Vec<usize>], inputs: &[Run<'a>]) -> Option<&'a str> {
    let mut totals = std::collections::BTreeMap::<&str, f64>::new();
    for path in paths.iter().filter(|p| p.len() > 1) {
        let rate = path.iter().map(|&i| inputs[i].rate).sum::<f64>();
        *totals.entry(inputs[path[0]].item).or_default() += rate;
    }
    if totals.len() < 2 {
        return None;
    }
    totals
        .into_iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(name, _)| name)
}

fn link_paths(
    block: &mut Block,
    inputs: &[Run],
    outlets: &[Run],
    paths: &[Vec<usize>],
    approaches: &BTreeSet<P>,
    variant: usize,
) -> Option<()> {
    let mut links = Vec::new();
    let mut busy = approaches.clone();
    for path in paths {
        let first = &inputs[path[0]];
        if first.paired.is_some() {
            continue;
        }
        let mut rate = path.iter().map(|&i| inputs[i].rate).sum::<f64>();
        let full = rate > data().belt_rate(first.item) * 0.5 + EPS;
        block.inlet(first.item, rate, first.window.head, full);
        for pair in path.windows(2) {
            let before = &inputs[pair[0]];
            let from = before.window.tail;
            let to = inputs[pair[1]].window.head;
            rate -= before.rate;
            if !busy.insert(from.next()) {
                return None;
            }
            links.push(Link {
                from,
                to,
                item: first.item.into(),
                rate,
            });
        }
    }
    let joined = !links.is_empty();
    for path in paths {
        let r = &inputs[*path.last()?];
        let end = r.window.tail.next();
        let board = &mut block.cell.board;
        if busy.contains(&end) || board.get(end).is_some_and(|e| e.name.ends_with("belt")) {
            // A feeder may stop by turning toward its own pickup. Its last
            // tile must never side-load a different, neighboring channel.
            let id = board.occ[&r.window.tail.p];
            board.entities[id].d = (r.window.face + 2) % 4;
        } else if board.get(end).is_none() {
            board.reserved.insert(end);
        }
    }
    let order = sequence(outlets);
    let mut total = 0.;
    for (i, &j) in order.iter().enumerate() {
        let o = &outlets[j];
        total += o.rate;
        if let Some(&next) = order.get(i + 1) {
            links.push(Link {
                from: o.window.tail,
                to: outlets[next].window.head,
                item: o.item.into(),
                rate: total,
            });
        } else {
            block.outlet(o.item, total, o.window.tail);
        }
    }
    route(block, &mut links, variant, joined)?;
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::P;

    fn run(x: i32, item: &'static str, rate: f64) -> Run<'static> {
        let pin = Pin::new(P(x, 0), E);
        Run {
            item,
            rate,
            paired: None,
            output: false,
            window: ports::Window {
                head: pin,
                tail: pin,
                face: N,
            },
        }
    }

    #[test]
    fn joined_paths_respect_load_item_and_direction() {
        let b = Board::default();
        let mut inputs = vec![
            run(0, "stone", 48.),
            run(5, "stone", 48.),
            run(10, "stone", 48.),
            run(15, "coal", 25.),
        ];
        let clear = BTreeSet::new();
        assert_eq!(
            chains(&b, &inputs, &clear, 150.),
            vec![vec![0, 1, 2], vec![3]]
        );
        assert_eq!(
            chains(&b, &inputs, &clear, 96.),
            vec![vec![0, 1], vec![2], vec![3]]
        );
        inputs[1].paired = Some(("copper-ore", 12.));
        let protected = BTreeSet::from([P(1, 0), P(11, 0)]);
        assert_eq!(chains(&b, &inputs, &protected, 150.).len(), inputs.len());
    }
}
