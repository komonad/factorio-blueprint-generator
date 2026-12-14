//! Candidate shared trunks compete for terminals. Each terminal belongs
//! to at most one selected pair, even when several savings overlap.

use super::*;

pub(super) fn combinations(values: &[usize], n: usize) -> Vec<Vec<usize>> {
    let mut result = Vec::new();
    if n > values.len() {
        return result;
    }
    let mut pos = (0..n).collect::<Vec<_>>();
    loop {
        result.push(pos.iter().map(|&i| values[i]).collect());
        let Some(k) = (0..n).rev().find(|&k| pos[k] < values.len() - n + k) else {
            break;
        };
        pos[k] += 1;
        for i in k + 1..n {
            pos[i] = pos[i - 1] + 1;
        }
    }
    result
}

type Edge = (usize, usize, f64);
#[derive(Default)]
struct Search {
    best: Vec<usize>,
    score: f64,
    active: Vec<usize>,
    remaining: usize,
}

impl Search {
    fn visit(&mut self, edges: &[Edge], candidates: &[usize], score: f64) {
        if score > self.score {
            self.score = score;
            self.best.clone_from(&self.active);
        }
        if self.remaining == 0 || candidates.is_empty() {
            return;
        }
        self.remaining -= 1;
        let mut options = BTreeMap::<usize, (usize, f64)>::new();
        for &id in candidates {
            let (a, b, q) = edges[id];
            for i in [a, b] {
                let x = options.entry(i).or_default();
                x.0 += 1;
                x.1 = x.1.max(q);
            }
        }
        // The sum of incident maxima counts each chosen edge twice.
        if score + options.values().map(|(_, q)| q / 2.).sum::<f64>() <= self.score + 1e-10 {
            return;
        }
        let (&pivot, _) = options.iter().min_by_key(|(_, p)| p.0).unwrap();
        for &id in candidates {
            let (a, b, q) = edges[id];
            if a != pivot && b != pivot {
                continue;
            }
            let next = candidates
                .iter()
                .copied()
                .filter(|&j| {
                    let (u, v, _) = edges[j];
                    a != u && a != v && b != u && b != v
                })
                .collect::<Vec<_>>();
            self.active.push(id);
            self.visit(edges, &next, score + q);
            self.active.pop();
            if self.remaining == 0 {
                return;
            }
        }
        let next = candidates
            .iter()
            .copied()
            .filter(|&j| edges[j].0 != pivot && edges[j].1 != pivot)
            .collect::<Vec<_>>();
        self.visit(edges, &next, score);
    }
}

/// Decompose disjoint material groups before searching. A dense component
/// keeps its best feasible incumbent when the search budget is exhausted.
pub(crate) fn match_pairs(count: usize, edges: &[Edge]) -> Vec<(usize, usize)> {
    let mut incident = vec![Vec::new(); count];
    for (id, &(i, j, w)) in edges.iter().enumerate() {
        if i != j && w > 0. && i < count && j < count {
            incident[i].push(id);
            incident[j].push(id);
        }
    }
    let mut seen = vec![false; count];
    let mut answer = Vec::new();
    for root in 0..count {
        if seen[root] || incident[root].is_empty() {
            continue;
        }
        let mut stack = vec![root];
        let mut group = Vec::new();
        while let Some(i) = stack.pop() {
            if std::mem::replace(&mut seen[i], true) {
                continue;
            }
            for &id in &incident[i] {
                let (a, b, _) = edges[id];
                if i == a {
                    group.push(id);
                }
                stack.push(if i == a { b } else { a });
            }
        }
        group.sort_by(|&i, &j| edges[j].2.total_cmp(&edges[i].2).then(i.cmp(&j)));
        let mut used = BTreeSet::new();
        let mut search = Search::default();
        for &id in &group {
            let (i, j, cost) = edges[id];
            if !used.contains(&i) && !used.contains(&j) {
                used.extend([i, j]);
                search.best.push(id);
                search.score += cost;
            }
        }
        search.remaining = (1_500_000 / group.len()).clamp(128, 100_000);
        search.visit(edges, &group, 0.);
        answer.extend(search.best);
    }
    answer.sort_unstable();
    answer
        .into_iter()
        .map(|id| (edges[id].0, edges[id].1))
        .collect()
}

pub(in crate::placement) fn pair_sources(
    g: &mut Graph,
    offsets: &mut Vec<P>,
    budget: f64,
    threshold: f64,
    balanced: &BTreeSet<String>,
) -> Answer<()> {
    let mut ends = BTreeMap::<Endpoint, Vec<P>>::new();
    for path in crate::placement::Topology::new(g)?.paths {
        if let crate::placement::topology::Origin::External(first) = path.start {
            ends.entry(first)
                .or_default()
                .push(real(g, path.end, false, offsets).p);
        }
    }
    let median = |mut v: Vec<i32>| {
        v.sort_unstable();
        f64::from(v[v.len() / 2] + v[(v.len() - 1) / 2]) / 2.
    };
    let points = g
        .external
        .iter()
        .map(|e| {
            let ps = ends.get(e).ok_or("原料没有可达的取料点")?;
            Ok((
                median(ps.iter().map(|p| p.0).collect()),
                median(ps.iter().map(|p| p.1).collect()),
            ))
        })
        .collect::<Answer<Vec<_>>>()?;
    let mut options = Vec::new();
    for i in 0..points.len() {
        let a = g.sink(g.external[i]);
        let capacity = data().belt_rate(&a.name);
        let saturated = balanced.contains(&a.name);
        for j in i + 1..points.len() {
            let b = g.sink(g.external[j]);
            if a.name != b.name
                || a.rate + b.rate > budget.min(capacity) + EPS
                || saturated && 2. * a.rate.max(b.rate) > capacity + EPS
            {
                continue;
            }
            let mut saving =
                points[i].0.min(points[j].0) - (points[i].1 - points[j].1).abs() * 0.6 - 2.;
            if saturated {
                saving = saving.max(threshold) + 1.;
            }
            if saving >= threshold {
                options.push((i, j, saving));
            }
        }
    }
    let mut selected = BTreeSet::new();
    let mut new = Vec::new();
    for (i, j) in match_pairs(points.len(), &options) {
        let [a, b] = [g.external[i], g.external[j]];
        let item = g.sink(a).name.clone();
        let rates = [(&*item, g.sink(a).rate), (&*item, g.sink(b).rate)];
        let id = split(g, &item, rates, true)?;
        offsets.push(P::default());
        new.push(at(id, 0));
        selected.extend([a, b]);
        g.edges.extend([(at(id, 0), a), (at(id, 1), b)]);
    }
    g.external.retain(|p| !selected.contains(p));
    g.external.extend(new);
    Ok(())
}

fn saving(a: P, z: P, b: P, t: P) -> i32 {
    let gap = |x: i32, y: i32, u: i32, v: i32| 0.max(u.min(v) - x.max(y)).max(x.min(y) - u.max(v));
    a.distance(z) + b.distance(t)
        - a.distance(b)
        - z.distance(t)
        - gap(a.0, b.0, z.0, t.0)
        - gap(a.1, b.1, z.1, t.1)
}

pub(in crate::placement) fn bundle(
    g: &mut Graph,
    offsets: &mut Vec<P>,
    threshold: f64,
) -> Answer<()> {
    let lanes = g
        .edges
        .iter()
        .enumerate()
        .filter_map(|(i, &(a, z))| {
            let src = g.source(a);
            if src.rate * 2. > data().belt_rate(&src.name) + EPS
                || src.name.contains('|')
                || junction(g.blocks[a.owner].kind)
                || junction(g.blocks[z.owner].kind)
            {
                return None;
            }
            Some((i, real(g, a, true, offsets).p, real(g, z, false, offsets).p))
        })
        .collect::<Vec<_>>();
    let mut options = Vec::new();
    for (k, &(i, a, z)) in lanes.iter().enumerate() {
        for &(j, b, t) in &lanes[k + 1..] {
            let (p, q) = (g.edges[i].1.owner, g.edges[j].1.owner);
            let finish = p == q && g.blocks[p].kind == "goal";
            if !finish && (p == q || g.blocks[p].kind == "goal" || g.blocks[q].kind == "goal") {
                continue;
            }
            let same = g.source(g.edges[i].0).name == g.source(g.edges[j].0).name;
            let gain = saving(a, z, b, t)
                - if finish {
                    0
                } else if same {
                    7
                } else {
                    11
                };
            if f64::from(gain) >= threshold {
                options.push((i, j, f64::from(gain)));
            }
        }
    }
    let selected = match_pairs(g.edges.len(), &options)
        .into_iter()
        .collect::<BTreeSet<_>>();
    for (i, j, gain) in options {
        if !selected.contains(&(i, j)) {
            continue;
        }
        let (a, z) = g.edges[i];
        let (b, t) = g.edges[j];
        let x = g.source(a).clone();
        let y = g.source(b).clone();
        let item = if x.name == y.name {
            x.name.clone()
        } else {
            format!("{}|{}", x.name, y.name)
        };
        let pair = [(&*x.name, x.rate), (&*y.name, y.rate)];
        let id = merge(
            g,
            &item,
            pair,
            json!({"lanes":[x.name,y.name],"saving":gain}),
        )?;
        offsets.push(P::default());
        g.edges[i].1 = at(id, 0);
        g.edges[j].1 = at(id, 1);
        if z.owner == t.owner {
            let end = &mut g.blocks[z.owner];
            end.cell.board = Board::default();
            for x in 0..4 {
                end.cell.board.belt(P(x, 0), E)?;
            }
            end.cell.board.port(P(4, 0), &item, true)?;
            end.cell.inputs = vec![Flow::new(&item, x.rate + y.rate, P(0, 0), E)];
            end.cell.origin = P::default();
            end.cell.size = P(5, 1);
            end.full.clear();
            g.blocks[id].details["sink"] = json!(z.owner);
            g.edges.push((at(id, 0), at(z.owner, 0)));
        } else {
            let fork = split(g, &item, pair, false)?;
            offsets.push(P::default());
            g.edges
                .extend([(at(id, 0), at(fork, 0)), (at(fork, 0), z), (at(fork, 1), t)]);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_shared_feeds_can_outweigh_the_longest_single_trunk() {
        let choices = [(0, 1, 10.), (0, 2, 7.), (1, 3, 7.), (4, 5, 3.)];
        assert_eq!(match_pairs(6, &choices), vec![(0, 2), (1, 3), (4, 5)]);
    }
}
