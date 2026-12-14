//! On a straight, unbranched run, retime all tunnel mouths together. An
//! inserter can touch either mouth, but the belt at its target must stay exposed.

use crate::board::*;
use crate::catalog::data;
use crate::plan::Answer;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Site {
    Hidden,
    Belt,
    Contact,
}

struct Line {
    first: P,
    layer: usize,
    d: u8,
    sites: Vec<Site>,
}

impl Line {
    fn at(&self, i: usize) -> P {
        self.first.step(self.d, i as i32)
    }

    /// Minimize pair count, then the number of existing surface tiles removed.
    fn plan(&self, cuts: &BTreeSet<P>) -> Option<Vec<(usize, usize)>> {
        let tier = if self.layer == 7 { "express" } else { "turbo" };
        let reach = data().belts[tier].reach as usize;
        let n = self.sites.len();
        let free = |i: usize| self.sites[i] != Site::Hidden && !cuts.contains(&self.at(i));
        let mut best = vec![None; n + 1];
        best[n] = Some((0, 0, n));
        for i in (0..n).rev() {
            if !free(i) {
                continue;
            }
            best[i] = best[i + 1].map(|(pairs, hidden, _)| (pairs, hidden, i));
            let mut removed = 0;
            for j in i + 2..n.min(i + reach + 1) {
                match self.sites[j - 1] {
                    Site::Contact => break,
                    Site::Belt => removed += 1,
                    Site::Hidden => {}
                }
                if free(j) {
                    if let Some((pairs, hidden, _)) = best[j + 1] {
                        let value = (pairs + 1, hidden + removed, j);
                        if best[i].is_none_or(|old| value < old) {
                            best[i] = Some(value);
                        }
                    }
                }
            }
        }
        let mut path = Vec::new();
        let mut i = 0;
        while i < n {
            let j = best[i]?.2;
            path.push((i, j));
            i = j + 1;
        }
        Some(path)
    }
}

#[derive(Default)]
pub(crate) struct Crossings {
    lines: Vec<Line>,
    owners: BTreeMap<P, usize>,
}

pub(super) fn sidefeed(b: &Board, p: P, d: u8) -> bool {
    [(d + 1) % 4, (d + 3) % 4].into_iter().any(|dir| {
        b.get(p.step(dir, -1)).is_some_and(|e| {
            e.d == dir
                && e.attrs["type"] != "input"
                && (e.name.ends_with("belt") || e.name.ends_with("splitter") || e.name == LOAD)
        })
    })
}

impl Crossings {
    pub fn new(b: &Board, pins: &BTreeSet<P>) -> Self {
        let mut fixed = pins.clone();
        for &[a, _, z, _] in &b.wires {
            fixed.extend([b.entities[a - 1].pos, b.entities[z - 1].pos]);
        }
        for (p, _, out) in &b.ports {
            if *out {
                fixed.insert(p.step(W, 1));
            }
        }
        let mut hands = BTreeSet::new();
        for e in &b.entities {
            if e.attrs.get("control_behavior").is_some() {
                fixed.insert(e.pos);
            }
            if e.name.ends_with("inserter") {
                let n = if e.name == "long-handed-inserter" {
                    2
                } else {
                    1
                };
                hands.extend([e.pos.step(e.d, n), e.pos.step(e.d, -n)]);
            }
        }
        let mut underground = BTreeSet::new();
        let mut parts = BTreeMap::new();
        for t in &b.tunnels {
            if t.layer != 1 && t.layer != 7 {
                continue;
            }
            if [t.a, t.b]
                .into_iter()
                .all(|p| !fixed.contains(&p) && !sidefeed(b, p, t.d))
            {
                parts.insert(t.a, (t.b, t.d, t.layer));
            }
            underground.extend(t.inside().map(|p| (p, t.d % 2, t.layer)));
        }
        for e in &b.entities {
            let layer = match e.name.as_str() {
                TURBO => 1,
                EXPRESS => 7,
                _ => continue,
            };
            let p = e.pos;
            if fixed.contains(&p)
                || sidefeed(b, p, e.d)
                || underground.contains(&(p, e.d % 2, layer))
            {
                continue;
            }
            parts.insert(p, (p, e.d, layer));
        }
        let mut follows = BTreeSet::new();
        for &(end, d, layer) in parts.values() {
            let q = end.step(d, 1);
            if parts.get(&q).is_some_and(|&(_, k, l)| (d, layer) == (k, l)) {
                follows.insert(q);
            }
        }
        let mut options = Self::default();
        for (&first, &(_, d, layer)) in &parts {
            if follows.contains(&first) {
                continue;
            }
            let mut sites = Vec::new();
            let mut p = first;
            let site = |p| {
                if hands.contains(&p) {
                    Site::Contact
                } else {
                    Site::Belt
                }
            };
            loop {
                let end = parts[&p].0;
                sites.push(site(p));
                if p != end {
                    sites.extend((1..p.distance(end)).map(|_| Site::Hidden));
                    sites.push(site(end));
                }
                p = end.step(d, 1);
                if !follows.contains(&p) {
                    break;
                }
            }
            if sites.len() < 3 {
                continue;
            }
            let surface = !sites.contains(&Site::Hidden);
            let line = Line {
                first,
                layer,
                d,
                sites,
            };
            let mut useful = false;
            for i in 1..line.sites.len() - 1 {
                if line.sites[i] != Site::Belt {
                    continue;
                }
                let p = line.at(i);
                if surface || line.plan(&BTreeSet::from([p])).is_some() {
                    options.owners.insert(p, options.lines.len());
                    useful = true;
                }
            }
            if useful {
                options.lines.push(line);
            }
        }
        options
    }

    pub fn allows(&self, p: P) -> bool {
        self.owners.contains_key(&p)
    }

    fn selected(&self, tree: &BTreeSet<P>) -> BTreeMap<usize, BTreeSet<P>> {
        let mut groups = BTreeMap::<usize, BTreeSet<P>>::new();
        for &p in tree {
            if let Some(&i) = self.owners.get(&p) {
                groups.entry(i).or_default().insert(p);
            }
        }
        groups
    }

    pub fn conflicts(&self, tree: &BTreeSet<P>) -> BTreeSet<P> {
        self.prioritized(tree, &BTreeMap::new())
    }

    pub fn prioritized(&self, tree: &BTreeSet<P>, priorities: &BTreeMap<P, u32>) -> BTreeSet<P> {
        let mut rejected = BTreeSet::new();
        for (i, cuts) in self.selected(tree) {
            let line = &self.lines[i];
            if line.plan(&cuts).is_some() {
                continue;
            }
            let mut accepted = BTreeSet::new();
            let mut cuts = cuts.into_iter().collect::<Vec<_>>();
            cuts.sort_by_key(|p| {
                (
                    std::cmp::Reverse(priorities.get(p).copied().unwrap_or_default()),
                    *p,
                )
            });
            for p in cuts {
                accepted.insert(p);
                if line.plan(&accepted).is_none() {
                    accepted.remove(&p);
                    rejected.insert(p);
                }
            }
        }
        rejected
    }

    pub fn apply(&self, b: &mut Board, tree: &BTreeSet<P>) -> Answer<()> {
        let mut replaced = BTreeSet::new();
        let mut removed = BTreeSet::new();
        let mut new = Vec::new();
        for (i, cuts) in self.selected(tree) {
            let line = &self.lines[i];
            let path = line.plan(&cuts).ok_or("热管跨越导致地下带配对失败")?;
            let layer = line.layer;
            let tier = if layer == 7 {
                "express-underground-belt"
            } else {
                "turbo-underground-belt"
            };
            for (i, site) in line.sites.iter().enumerate() {
                if *site == Site::Hidden {
                    continue;
                }
                replaced.insert(line.at(i));
                removed.insert(line.at(i));
            }
            for (i, j) in path {
                let a = line.at(i);
                let z = line.at(j);
                if i == j {
                    let e = &mut b.entities[b.occ[&a]];
                    e.name = if layer == 7 { EXPRESS } else { TURBO }.into();
                    e.attrs = json!({});
                    removed.remove(&a);
                } else {
                    new.push(Tunnel {
                        a,
                        b: z,
                        d: line.d,
                        layer,
                    });
                    for (p, kind) in [(a, "input"), (z, "output")] {
                        let e = &mut b.entities[b.occ[&p]];
                        e.name = tier.into();
                        e.attrs = json!({"type":kind});
                        removed.remove(&p);
                    }
                }
            }
        }
        if replaced.is_empty() {
            return Ok(());
        }
        b.tunnels.retain(|t| !replaced.contains(&t.a));
        b.tunnels.extend(new);
        remove(b, &removed);
        Ok(())
    }
}

/// Occupancy uses zero-based vector indices; circuit endpoints use entity numbers.
pub(super) fn remove(b: &mut Board, removed: &BTreeSet<P>) {
    if removed.is_empty() {
        return;
    }
    let mut ids = Vec::with_capacity(b.entities.len());
    let mut next = 0;
    b.entities.retain(|e| {
        let keep = !removed.contains(&e.pos);
        if keep {
            next += 1;
        }
        ids.push(if keep { next } else { 0 });
        keep
    });
    b.occ.retain(|_, i| {
        let id = ids[*i];
        if id == 0 {
            return false;
        }
        *i = id - 1;
        true
    });
    for [a, _, z, _] in &mut b.wires {
        *a = ids[*a - 1];
        *z = ids[*z - 1];
        debug_assert!(*a > 0 && *z > 0);
    }
}

/// An otherwise clear tunnel cannot be opened if a lateral belt would then feed
/// into it. Keep those spans available to the heat solver until it can place
/// a physical obstruction. All other clear spans become surface belts.
pub(super) fn open(b: &mut Board) -> Answer<()> {
    let mut keep = Vec::new();
    for t in std::mem::take(&mut b.tunnels) {
        let lateral = t.layer != 3 && t.inside().any(|p| sidefeed(b, p, t.d));
        if lateral {
            keep.push(t);
        } else {
            b.tunnels.push(t);
        }
    }
    b.open_spans()?;
    b.tunnels.extend(keep);
    Ok(())
}
