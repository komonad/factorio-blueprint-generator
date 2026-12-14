//! Source sizing depends on the length of the routed heat network. When a
//! second tower would pay for itself, move whole input banks and reroute
//! only from a fresh, pre-routing board. Fluid endpoints remain fixed.
use super::*;

#[derive(Debug)]
struct Bank {
    first: i32,
    length: i32,
}

/// Place ordered, indivisible banks on the free intervals of the first
/// column. A prefix minimum gives the least total displacement in O(banks × height).
fn positions(groups: &[Bank], free: &[bool]) -> Option<Vec<i32>> {
    let mut prev = vec![0usize; free.len() + 1];
    let mut back = Vec::new();
    for group in groups {
        let n = group.length as usize;
        let mut here = vec![usize::MAX; prev.len()];
        let mut trace = vec![0; prev.len()];
        let mut span = 0;
        for y in 1..prev.len() {
            span = if free[y - 1] { span + 1 } else { 0 };
            here[y] = here[y - 1];
            trace[y] = trace[y - 1];
            if span >= n {
                let start = y - n;
                let distance = (start as i32 - group.first).unsigned_abs() as usize;
                let score = prev[start].saturating_add(n.saturating_mul(distance));
                if score < here[y] {
                    here[y] = score;
                    trace[y] = start;
                }
            }
        }
        if *here.last()? == usize::MAX {
            return None;
        }
        back.push(trace);
        prev = here;
    }
    let mut end = free.len();
    let mut starts = Vec::new();
    for trace in back.into_iter().rev() {
        end = trace[end];
        starts.push(end as i32);
    }
    starts.reverse();
    Some(starts)
}

fn candidate(base: &Board, links: &[Link], size: P, y: i32) -> Option<(Board, Vec<Link>)> {
    if y < 1 || y + 4 >= size.1 {
        return None;
    }
    let tower = base.entities.iter().position(|e| e.name == TOWER)?;
    let p = base.entities[tower].pos;
    let arm = *base.occ.get(&P(1, p.1))?;
    let source = *base.occ.get(&P(0, p.1))?;
    let mut b = base.clone();
    let mut inputs = BTreeMap::new();
    for (i, (pos, k, out)) in b.ports.iter().enumerate().skip(1) {
        if !*out && !data().is_fluid(k) {
            inputs.insert(pos.1, (i, b.occ.remove(pos)?));
        }
    }
    let mut bands = Vec::<Bank>::new();
    for (&row, &(port, _)) in &inputs {
        if let Some(last) = bands.last_mut() {
            if last.first + last.length == row
                && b.ports[inputs[&last.first].0].1 == b.ports[port].1
            {
                last.length += 1;
                continue;
            }
        }
        bands.push(Bank {
            first: row,
            length: 1,
        });
    }
    for i in [tower, source, arm] {
        for q in b.entities[i].tiles() {
            b.occ.remove(&q);
        }
    }
    let mut occupy = |i: usize, q: P| -> Option<()> {
        b.entities[i].pos = q;
        for tile in b.entities[i].tiles() {
            if b.reserved.contains(&tile) || b.occ.insert(tile, i).is_some() {
                return None;
            }
        }
        Some(())
    };
    occupy(tower, P(3, y))?;
    occupy(arm, P(1, y + 1))?;
    occupy(source, P(0, y + 1))?;
    b.ports[0].0 = P(0, y + 1);
    let fuel = b.ports[0].1.clone();
    super::add_tower(&mut b, P(3, y + 3), y + 2, &fuel).ok()?;
    let free = (0..size.1)
        .map(|row| {
            [P(0, row), P(1, row)]
                .iter()
                .all(|q| !b.occ.contains_key(q) && !b.reserved.contains(q))
        })
        .collect::<Vec<_>>();
    let mut mapping = BTreeMap::new();
    for (bank, new) in bands.iter().zip(positions(&bands, &free)?) {
        for i in 0..bank.length {
            let (port, index) = inputs[&(bank.first + i)];
            let q = P(0, new + i);
            mapping.insert(b.ports[port].0, q);
            b.ports[port].0 = q;
            b.entities[index].pos = q;
            b.occ.insert(q, index);
        }
    }
    let mut guard = BTreeSet::new();
    let mut adjusted = Vec::new();
    for link in links {
        let mut from = link.from;
        if let Some(&q) = mapping.get(&from.p) {
            from.p = q;
        }
        for tile in [from.next(), link.to.before()] {
            if b.occ.contains_key(&tile) || !guard.insert(tile) {
                return None;
            }
        }
        adjusted.push(Link {
            from,
            to: link.to,
            item: link.item.clone(),
            rate: link.rate,
        });
    }
    Some((b, adjusted))
}

fn score(params: &Value) -> u64 {
    params["estimated_startup_s"]
        .as_u64()
        .unwrap_or(u64::MAX)
        .saturating_add(4 * params["pipes"].as_u64().unwrap_or_default())
}

/// Compare both sources on their realized route lengths. Keep the complete
/// single-tower solution available throughout speculative rerouting.
pub(super) fn route(
    b: &mut Board,
    size: P,
    links: &[Link],
    job: &Job,
    trial: usize,
) -> Answer<usize> {
    let mut best = b.clone();
    let mut rounds = super::solve(&mut best, size, links, job, trial)?;
    let required = battery::required(&best);
    if required > 2 && battery::augment(&mut best, size).is_err() {
        // A second routing pass can change the load again. Prefer inserting
        // sources on a completed feeder and rebuild it only if it cannot grow.
        best = battery::rebuild(b, size, links, trial, required)?;
        rounds += super::solve(&mut best, size, links, job, trial)?;
        battery::augment(&mut best, size)?;
    }
    let base = super::finish(&mut best)?;
    let penalty = compact::EXTRA_SOURCE_SECONDS;
    if base["sources"] == 1
        && base["estimated_startup_s"].as_u64().unwrap_or_default() > penalty * 2
    {
        let mut cost = score(&base);
        let y = b.ports[0].0 .1;
        let mut tried = BTreeSet::new();
        let mut loads = best
            .entities
            .iter()
            .filter(|e| data().heat_watts.get(&e.name).is_some_and(|&v| v > 0.))
            .map(|e| e.pos.1)
            .collect::<Vec<_>>();
        loads.sort_unstable();
        let middle = loads.get(loads.len() / 2).copied().unwrap_or(size.1 / 2);
        for start in [
            y,
            y - 3,
            y - 1,
            y - 2,
            middle - 2,
            middle - 5,
            middle + 1,
            size.1 / 3,
            2 * size.1 / 3,
            1,
            size.1 - 5,
            size.1 / 2 - 2,
        ] {
            if !tried.insert(start) {
                continue;
            }
            let Some((mut alt, nets)) = candidate(b, links, size, start) else {
                continue;
            };
            let Ok(extra) = super::solve(&mut alt, size, &nets, job, trial) else {
                continue;
            };
            rounds += extra;
            let Ok(other) = super::finish(&mut alt) else {
                continue;
            };
            let price = score(&other).saturating_add(penalty);
            if price < cost {
                best = alt;
                cost = price;
                if other["estimated_startup_s"].as_u64().unwrap_or_default() <= 2 * penalty {
                    break;
                }
            }
        }
    }
    *b = best;
    Ok(rounds)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reflow_preserves_contiguous_banks() {
        let bands = [
            Bank {
                first: 0,
                length: 2,
            },
            Bank {
                first: 2,
                length: 3,
            },
        ];
        assert_eq!(
            positions(&bands, &[true, true, false, false, true, true, true]),
            Some(vec![0, 4])
        );
        assert!(positions(&bands, &[true, true, false, true, true, false, true]).is_none());
    }
}
