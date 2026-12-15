//! Reassign powered beacon sites jointly within service groups.
//! Interchangeability is determined by the recipients' aggregate service,
//! including the transfer rate available at each machine.
mod exchange;
use super::*;
use crate::normalize::{fields, Effects, Score};
use std::cmp::Reverse;

pub(crate) fn reflections(machine: &Entity, p: P) -> impl Iterator<Item = P> {
    let center = machine.pos + machine.pos + P(machine.size.0 % 2, machine.size.1 % 2);
    let delta = center - (p + p + P(1, 1));
    [
        (delta.0.abs() >= machine.size.0 + 3 && delta.1.abs() < machine.size.1)
            .then_some(p + P(delta.0, 0)),
        (delta.1.abs() >= machine.size.1 + 3 && delta.0.abs() < machine.size.0)
            .then_some(p + P(0, delta.1)),
    ]
    .into_iter()
    .flatten()
}

#[derive(Default)]
struct Neighborhood {
    movable: Vec<usize>,
    legal: BTreeMap<P, Vec<usize>>,
}

struct Anchor {
    pos: P,
    blocked: Vec<usize>,
    neighbors: Vec<usize>,
    opposite: BTreeSet<usize>,
    distance: i64,
    external_gain: i32,
}

impl Anchor {
    fn index(border: &Border<'_>, pads: &BTreeMap<P, Vec<usize>>, center: P) -> Vec<Self> {
        let ids = pads
            .keys()
            .enumerate()
            .map(|(i, &p)| (p, i))
            .collect::<BTreeMap<_, _>>();
        pads.keys()
            .map(|&p| {
                let q = p + p + P(1, 1) - center;
                let distance = i64::from(q.0).pow(2) + i64::from(q.1).pow(2);
                let blocked = square(p, 5).filter_map(|p| ids.get(&p).copied()).collect();
                let neighbors = (0..4)
                    .filter_map(|d| ids.get(&p.step(d, 3)).copied())
                    .collect();
                let opposite = border
                    .opposite(p)
                    .filter_map(|p| ids.get(&p).copied())
                    .collect();
                Self {
                    pos: p,
                    blocked,
                    neighbors,
                    opposite,
                    distance,
                    external_gain: border.score(&BTreeSet::from([p])).key().0,
                }
            })
            .collect()
    }
}

// Each added anchor removes its collision neighborhood. Sharing an edge
// and matching a reflection have equal weight, independent of orientation.
fn grow(sites: &[Anchor], initial: usize, count: usize) -> Option<Vec<P>> {
    let mut free = vec![true; sites.len()];
    let mut gain = sites.iter().map(|a| a.external_gain).collect::<Vec<_>>();
    let mut result = Vec::with_capacity(count);
    let mut chosen = initial;
    loop {
        let site = &sites[chosen];
        result.push(site.pos);
        if result.len() == count {
            return Some(result);
        }
        for &i in &site.blocked {
            free[i] = false;
        }
        for &i in site.neighbors.iter().chain(&site.opposite) {
            gain[i] += 2;
        }
        chosen = sites
            .iter()
            .enumerate()
            .filter(|(i, _)| free[*i])
            .max_by_key(|(i, s)| (gain[*i], Reverse(s.distance), Reverse(s.pos)))?
            .0;
    }
}

struct Border<'a> {
    board: &'a Board,
    fields: &'a BTreeMap<P, Effects>,
    fixed: BTreeSet<P>,
    parallel: i32,
}

impl<'a> Border<'a> {
    fn new(board: &'a Board, fields: &'a BTreeMap<P, Effects>, present: &BTreeSet<P>) -> Self {
        let mut fixed = board
            .entities
            .iter()
            .filter(|e| e.name == BEACON)
            .map(|e| e.pos)
            .collect::<BTreeSet<_>>();
        let parallel = crate::report::physical::parallel(&fixed);
        for p in present {
            fixed.remove(p);
        }
        Self {
            board,
            fields,
            fixed,
            parallel,
        }
    }

    fn opposite(&self, p: P) -> impl Iterator<Item = P> + '_ {
        self.fields[&p]
            .machines
            .iter()
            .flat_map(move |&i| reflections(&self.board.entities[i], p))
    }

    // Pairs of fixed sites are constant. A fixed neighbor gains a reflection
    // only when none of its other recipients already supplies one.
    fn score(&self, sites: &BTreeSet<P>) -> Pattern {
        let mut links = Score::default();
        let mut reflected = BTreeSet::new();
        for &p in sites {
            for &q in sites.range(..p).chain(
                self.fixed
                    .range(P(p.0 - 5, i32::MIN)..=P(p.0 + 5, i32::MAX)),
            ) {
                links.pair(p, q, 1);
            }
            for q in self.opposite(p) {
                if sites.contains(&q) {
                    reflected.insert(p);
                } else if self.fixed.contains(&q) {
                    reflected.insert(p);
                    if !self.opposite(q).any(|r| self.fixed.contains(&r)) {
                        reflected.insert(q);
                    }
                }
            }
        }
        Pattern {
            links,
            mirrors: reflected.len() as i32,
        }
    }

    fn fits(&self, sites: &BTreeSet<P>) -> bool {
        let all = self.fixed.union(sites).copied().collect();
        crate::report::physical::parallel(&all) <= self.parallel
    }
}

struct Pattern {
    links: Score,
    mirrors: i32,
}

impl Pattern {
    fn key(&self) -> (i32, i32, i32) {
        (
            2 * (self.links.touching - self.links.stagger) + self.mirrors,
            self.mirrors,
            self.links.joins,
        )
    }
}

struct Service {
    machine: usize,
    fixed: usize,
    step: usize,
    limit: f64,
    group: usize,
}

impl Neighborhood {
    fn solve(
        &self,
        b: &Board,
        fields: &BTreeMap<P, Effects>,
        loads: &[Group],
        owner: &BTreeMap<usize, usize>,
        plan: &Plan,
    ) -> Option<BTreeSet<P>> {
        let present = self
            .movable
            .iter()
            .map(|&id| b.entities[id].pos)
            .collect::<BTreeSet<_>>();
        if self.legal.len() <= present.len() || !present.iter().all(|p| self.legal.contains_key(p))
        {
            return None;
        }
        let mut hits = BTreeMap::new();
        for p in &present {
            for &id in &self.legal[p] {
                *hits.entry(id).or_insert(0usize) += 1;
            }
        }
        let group_ids = hits.keys().map(|id| owner[id]).collect::<BTreeSet<_>>();
        let mut service = vec![];
        let mut lo = P(i32::MAX, i32::MAX);
        let mut hi = P(i32::MIN, i32::MIN);
        for (index, &group) in group_ids.iter().enumerate() {
            let g = &loads[group];
            let [(step, _)] = g.rates.as_slice() else {
                return None;
            };
            for &p in &g.positions {
                let id = b.occ[&p];
                let e = &b.entities[id];
                let fixed = coverage_at(b, p, e.size.0) - hits.get(&id).copied().unwrap_or(0);
                let limit = g.limit(b, plan, p);
                service.push(Service {
                    machine: id,
                    fixed,
                    step: *step,
                    limit,
                    group: index,
                });
                let c = p + p + P(e.size.0 % 2, e.size.1 % 2);
                lo = P(lo.0.min(c.0), lo.1.min(c.1));
                hi = P(hi.0.max(c.0), hi.1.max(c.1));
            }
        }
        let rates = |sites: &BTreeSet<P>| {
            let mut hits = BTreeMap::new();
            for p in sites {
                for &id in &self.legal[p] {
                    *hits.entry(id).or_insert(0usize) += 1;
                }
            }
            let mut speed = vec![0.; group_ids.len()];
            for s in &service {
                let n = s.fixed + hits.get(&s.machine).copied().unwrap_or(0);
                speed[s.group] += plan.processes[s.step].capacity(n).min(s.limit);
            }
            speed
        };
        let center = P((lo.0 + hi.0) / 2, (lo.1 + hi.1) / 2);
        let border = Border::new(b, fields, &present);
        let anchors = Anchor::index(&border, &self.legal, center);
        // Adjacent footprints repeat every three tiles. Cover every translation
        // of this lattice, then grow on the full set of legal sites.
        let mut starts = BTreeMap::new();
        for (i, s) in anchors.iter().enumerate() {
            let key = if present.len() == 1 {
                s.pos
            } else {
                P(s.pos.0.rem_euclid(3), s.pos.1.rem_euclid(3))
            };
            let candidate = (Reverse(s.external_gain), s.distance, i);
            let old = starts.entry(key).or_insert(candidate);
            *old = (*old).min(candidate);
        }
        let floor = rates(&present);
        let existing = border.score(&present);
        let mut best = existing.key();
        let mut result = None;
        let mut distance = i64::MAX;
        for &(_, _, i) in starts.values() {
            let Some(pads) = grow(&anchors, i, present.len()) else {
                continue;
            };
            let candidate = pads.into_iter().collect::<BTreeSet<_>>();
            let profile = border.score(&candidate);
            let value = profile.key();
            let bias = candidate
                .iter()
                .map(|&p| {
                    let q = p + p + P(1, 1) - center;
                    i64::from(q.0).pow(2) + i64::from(q.1).pow(2)
                })
                .sum::<i64>();
            if value < best
                || (value == best && (result.is_none() || bias >= distance))
                || profile.links.joins < existing.links.joins
                || profile.links.stagger > existing.links.stagger
                || rates(&candidate)
                    .iter()
                    .zip(&floor)
                    .any(|(q, f)| q + EPS < *f)
                || !border.fits(&candidate)
            {
                continue;
            }
            best = value;
            distance = bias;
            result = Some(candidate);
        }
        result
    }
}

pub(crate) fn balance(
    b: &mut Board,
    cells: &[Cell],
    offsets: &[P],
    plan: &Plan,
    job: &crate::plan::Job,
) {
    if !b.entities.iter().any(|e| e.name == BEACON) {
        return;
    }
    let loads = groups(cells, offsets);
    let owner = loads
        .iter()
        .enumerate()
        .flat_map(|(i, g)| g.positions.iter().map(move |p| (p, i)))
        .filter_map(|(p, i)| b.occ.get(p).map(|&id| (id, i)))
        .collect::<BTreeMap<_, _>>();
    let effects = fields(b);
    let (lo, hi) = b.bounds();
    let mut frozen = b
        .wires
        .iter()
        .flat_map(|w| [w[0] - 1, w[2] - 1])
        .collect::<BTreeSet<_>>();
    for t in &b.tunnels {
        if t.layer != 3 {
            frozen.extend(t.inside().filter_map(|q| b.occ.get(&q)));
        }
    }
    let key = |p: &P| {
        let f = effects.get(p)?;
        if (!job.platform() && f.grids.is_empty()) || !f.heat.is_empty() || f.machines.is_empty() {
            return None;
        }
        let covered = f
            .machines
            .iter()
            .map(|id| owner.get(id).copied())
            .collect::<Option<BTreeSet<_>>>()?;
        Some((covered, &f.grids))
    };
    let mut regions = BTreeMap::<_, Neighborhood>::new();
    for (id, e) in b.entities.iter().enumerate() {
        if e.name != BEACON || frozen.contains(&id) {
            continue;
        }
        if let Some(k) = key(&e.pos) {
            regions.entry(k).or_default().movable.push(id);
        }
    }
    for (&p, f) in &effects {
        if p.0 < lo.0 + 2 || p.0 >= hi.0 - 2 || p.1 < lo.1 + 1 || p.1 >= hi.1 - 1 {
            continue;
        }
        let Some(region) = key(&p).and_then(|k| regions.get_mut(&k)) else {
            continue;
        };
        region.legal.insert(p, f.machines.clone());
    }
    for mut region in regions.into_values() {
        let movable = region.movable.iter().copied().collect::<BTreeSet<_>>();
        region.legal.retain(|&p, _| {
            square(p, 3).all(|q| b.occ.get(&q).is_none_or(|i| movable.contains(i)))
        });
        if region
            .movable
            .iter()
            .any(|&i| b.entities[i].attrs != b.entities[region.movable[0]].attrs)
        {
            continue;
        }
        let Some(sites) = region.solve(b, &effects, &loads, &owner, plan) else {
            continue;
        };
        for &id in &region.movable {
            for p in b.entities[id].tiles() {
                b.occ.remove(&p);
            }
        }
        region.movable.sort_by_key(|&id| b.entities[id].pos);
        for (id, p) in region.movable.into_iter().zip(sites) {
            b.entities[id].pos = p;
            for q in b.entities[id].tiles() {
                let old = b.occ.insert(q, id);
                debug_assert!(old.is_none());
            }
        }
    }
    if !job.platform() {
        exchange::improve(b, job, plan, &loads);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mirror_axis_uses_machine_footprint_parity() {
        let odd = Entity::new("assembling-machine-3", P(6, 6), N, json!({}));
        let even = Entity::new("electromagnetic-plant", P(6, 6), N, json!({}));
        assert_eq!(reflections(&odd, P(6, 1)).collect::<Vec<_>>(), [P(6, 11)]);
        assert_eq!(reflections(&even, P(6, 1)).collect::<Vec<_>>(), [P(6, 10)]);
        assert!(reflections(&odd, P(0, 0)).next().is_none());
    }

    #[test]
    fn a_single_move_can_restore_a_fixed_neighbors_reflection() {
        let mut b = Board::default();
        b.add("assembling-machine-3", P(6, 6), N, json!({}))
            .unwrap();
        b.beacon(P(6, 1)).unwrap();
        b.beacon(P(7, 11)).unwrap();
        let fields = fields(&b);
        let current = BTreeSet::from([P(7, 11)]);
        let border = Border::new(&b, &fields, &current);
        assert_eq!(border.score(&current).mirrors, 0);
        let pair = BTreeSet::from([P(6, 11)]);
        assert_eq!(border.score(&pair).mirrors, 2);
        assert!(border.score(&pair).key() > border.score(&current).key());
    }
}
