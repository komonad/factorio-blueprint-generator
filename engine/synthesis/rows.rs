//! Enumerate machine counts, adjacent suppliers, lane assignments and pickup
//! windows before the block receives a location or a set of shared beacons.
use super::{hands, *};
use crate::{catalog::Rates, geometry::fluid_sockets, weave};
use std::cmp::Reverse;

#[derive(Clone)]
struct Track<'a> {
    items: Vec<&'a str>,
    full: bool,
    tier: &'static str,
}

fn tracks<'a>(plan: &Plan, rates: &'a Rates, limit: f64) -> Vec<Vec<Track<'a>>> {
    if rates.is_empty() {
        return vec![vec![]];
    }
    if rates.len() > 4 {
        return Vec::new();
    }
    let mut assignments = Vec::new();
    for mask in 1..1usize << rates.len() {
        let mut tracks = Vec::new();
        for i in 0..2 {
            let names = rates
                .keys()
                .enumerate()
                .filter_map(|(j, k)| ((mask >> j) & 1 == 1 - i).then_some(k.as_str()))
                .collect::<Vec<_>>();
            if names.is_empty() {
                continue;
            }
            if names.len() > 2 {
                tracks.clear();
                break;
            }
            let factor = if i == 0 { 1. } else { 0.75 };
            let ceiling = |k: &str| factor * limit.min(data().belt_rate(k) * 0.5);
            let full = names.len() == 1 && rates[names[0]] > ceiling(names[0]) + EPS;
            if names
                .iter()
                .any(|k| rates[*k] > ceiling(k) * if full { 2. } else { 1. } + EPS)
            {
                tracks.clear();
                break;
            }
            tracks.push(Track {
                items: names,
                full,
                tier: if i == 0 { TURBO } else { EXPRESS },
            });
        }
        if !tracks.is_empty() {
            assignments.push(tracks)
        }
    }
    assignments.sort_by_cached_key(|u| {
        let n = u.iter().filter(|t| t.full).count();
        let local = u
            .iter()
            .filter(|t| t.full && !plan.inputs_s.contains_key(t.items[0]))
            .count();
        let load = u
            .iter()
            .map(|t| t.items.iter().map(|k| rates[*k]).sum::<f64>())
            .fold(0., f64::max);
        (
            u.len(),
            local,
            n,
            (1e5 * load).round() as i64,
            u[0].items.first().copied().unwrap_or_default().to_owned(),
            Reverse(u[0].items.len()),
            u[0].items.last().copied().unwrap_or_default().to_owned(),
        )
    });
    assignments
}

fn mix(c: &mut Block, track: &Track<'_>, rates: &Rates, p: P, d: u8) -> Option<()> {
    for (i, &k) in track.items.iter().enumerate() {
        let face = if track.items.len() == 1 { d } else { [S, N][i] };
        c.inlet(k, rates[k], Pin::new(p, face), track.full);
    }
    c.cell.board.add(track.tier, p, d, json!({})).ok()?;
    Some(())
}

struct Geometry {
    size: i32,
    count: i32,
    pitch: i32,
    top: i32,
    left: i32,
    phase: i32,
}
impl Geometry {
    fn edge(&self) -> i32 {
        (self.count - 1) * self.pitch + self.size - 1
    }
    fn centers(&self) -> Vec<i32> {
        (0..self.count)
            .map(|i| i * self.pitch + self.size / 2)
            .collect()
    }
}

fn inputs(
    c: &mut Block,
    g: &Geometry,
    tracks: &[Track<'_>],
    rates: &Rates,
    hands: &[hands::Pickup],
    counter: bool,
) -> Option<Vec<Vec<i32>>> {
    let y = g.top - 2;
    let edge = g.edge();
    if tracks.is_empty() {
        return Some(vec![]);
    }
    let first = &tracks[0];
    if tracks.len() == 1 {
        let x = g.left - i32::from(first.items.len() > 1);
        mix(c, first, rates, P(x, y), E)?;
        for col in x + 1..=edge {
            let p = P(col, y);
            c.cell.board.belt(p, E).ok()?;
            for k in &first.items {
                c.cell.board.tag(p, k)
            }
        }
        c.cell.board.reserved.insert(P(edge + 1, y));
        return Some(vec![(g.left..=edge).collect()]);
    }
    let second = &tracks[1];
    let x = g.left - g.phase;
    let windows = (0..g.count)
        .map(|i| {
            (
                i * g.pitch,
                i * g.pitch + g.size - 1,
                hands[0].hands.len(),
                hands[1].hands.len(),
            )
        })
        .collect::<Vec<_>>();
    let initial = if counter { [0, weave::DORMANT] } else { [0, 3] };
    let path = weave::schedule_windows(x, edge, &windows, initial, counter.then_some(1))?;
    if counter {
        for (t, col, dir) in [(first, x, E), (second, edge, W)] {
            if t.items.len() == 1 {
                let k = t.items[0];
                c.inlet(k, rates[k], Pin::new(P(col, y), dir), t.full);
            } else {
                mix(c, t, rates, P(col, y).step(dir, -1), dir)?;
            }
        }
    } else {
        mix(c, second, rates, P(x - 4, y), E)?;
        mix(c, first, rates, P(x - 1, y), E)?;
    }
    let dirs = [E, if counter { W } else { E }];
    let b = &mut c.cell.board;
    let exposed = weave::materialize(b, x, y, &path, initial, dirs).ok()?;
    for (i, run) in exposed.iter().enumerate() {
        let end = if dirs[i] == E {
            run.last()
        } else {
            run.first()
        }?;
        let after = P(*end, y).step(dirs[i], 1);
        if !b.occ.contains_key(&after) {
            b.reserved.insert(after);
        }
        for &x in run {
            for k in &tracks[i].items {
                b.tag(P(x, y), k);
            }
        }
    }
    Some(exposed.into())
}

pub(super) fn fluid_machine(
    b: &mut Board,
    plan: &Plan,
    step: usize,
    p: P,
    d: u8,
    manage: bool,
) -> Option<()> {
    let op = &plan.processes[step];
    b.machine(op, p, d).ok()?;
    for socket in fluid_sockets(&op.machine, &op.recipe, d).ok()? {
        let k = socket.fluid;
        let mut q = p + P(socket.dx, socket.dy);
        if b.openings.insert(q, k.clone()).is_some_and(|old| old != k) {
            return None;
        }
        if !socket.primary {
            continue;
        }
        let dir = socket.direction;
        // A converter of two coproducts may draw only surplus fluid if
        // another process requires the same refinery fraction directly.
        if manage
            && socket.inlet
            && plan.processes.iter().any(|r| {
                r.outputs.contains_key(&k)
                    && r.outputs
                        .keys()
                        .any(|t| t != &k && op.outputs.contains_key(t))
            })
            && plan
                .processes
                .iter()
                .filter(|v| v.inputs.contains_key(&k))
                .nth(1)
                .is_some()
        {
            b.add("overflow-valve", q, (dir + 2) % 4, json!({})).ok()?;
            b.tag(q, &k);
            q = q.step(dir, 1);
        }
        b.pipe(q, &k).ok()?;
        b.faces.push((q, dir, k));
    }
    Some(())
}

struct Order<'a> {
    plan: &'a Plan,
    policy: &'a Policy,
    step: usize,
    item: &'a str,
    rate: f64,
    runs: f64,
}

fn pads(points: impl Iterator<Item = i32>, center: i32, y: i32) -> Vec<P> {
    let mut xs = points.map(|x| P(x, y)).collect::<Vec<_>>();
    xs.sort_by_key(|p| ((p.0 - center).abs(), p.0));
    xs
}

impl Order<'_> {
    fn build(
        &self,
        g: &Geometry,
        feed: &Rates,
        tracks: &[Track<'_>],
        direct: &[&str],
        counter: bool,
    ) -> Option<Block> {
        let op = &self.plan.processes[self.step];
        let output_fluid = data().is_fluid(self.item);
        let sockets = fluid_sockets(&op.machine, &op.recipe, N).ok()?;
        let port = sockets.iter().find(|s| s.inlet).or_else(|| sockets.first());
        let target = if tracks.is_empty() {
            N
        } else if port.is_some_and(|s| s.inlet) || !output_fluid {
            W
        } else if port.is_some_and(|s| s.direction == N) {
            S
        } else {
            port?.direction
        };
        let d = port.map_or(N, |s| (target + 4 - s.direction) % 4);
        let centers = g.centers();
        let y = g.top + g.size / 2;
        let mut c = Block::new("row", self.step);
        for &x in &centers {
            fluid_machine(&mut c.cell.board, self.plan, self.step, P(x, y), d, false)?;
        }
        c.cell.services.push(Service {
            step: self.step,
            required: self.runs,
            centers: centers.iter().map(|&x| P(x, y)).collect(),
        });
        for (i, &k) in direct.iter().enumerate() {
            let step = provider(self.plan, k)?;
            let q = self.runs * op.inputs[k];
            let work = needs(self.plan, step, k, q);
            if work * self.policy.margin
                > self.plan.processes[step].capacity(self.policy.towers) + EPS
            {
                return None;
            }
            let (x, arm, d) = if i == 0 {
                (-4, -1, E)
            } else {
                (g.size + 3, g.size, W)
            };
            let center = P(x, 2);
            fluid_machine(&mut c.cell.board, self.plan, step, center, d, false)?;
            c.cell.services.push(Service {
                step,
                required: work,
                centers: vec![center],
            });
            let ys = pads(g.top..(g.top + g.size).min(5), 2, arm)
                .into_iter()
                .map(|p| P(p.1, p.0))
                .collect::<Vec<_>>();
            hands::transfer(&mut c.cell.board, &ys, d, k, q, self.policy, None)?;
        }
        let picks = tracks
            .iter()
            .map(|track| {
                let loads = track
                    .items
                    .iter()
                    .map(|&k| (k, feed[k] / g.count as f64))
                    .collect::<Vec<_>>();
                hands::pickup(&loads, g.size as usize, self.policy)
            })
            .collect::<Option<Vec<_>>>()?;
        let exposed = inputs(&mut c, g, tracks, feed, &picks, counter)?;
        let oy = g.top + g.size + 1;
        let mut drops = Vec::new();
        for (j, &center) in centers.iter().enumerate() {
            let start = j as i32 * g.pitch;
            let xs = start..start + g.size;
            for (t, group) in picks.iter().enumerate() {
                let contacts = pads(
                    exposed[t].iter().copied().filter(|x| xs.contains(x)),
                    center,
                    g.top - 1,
                );
                hands::place(&mut c.cell.board, &contacts, S, group, &tracks[t].items)?;
                if self.policy.flexible && contacts.len() > group.hands.len() {
                    c.cell
                        .board
                        .hands
                        .push((contacts[..group.hands.len()].to_vec(), contacts));
                }
            }
            if !output_fluid {
                let positions = pads(xs, center, oy - 1);
                let n = hands::transfer(
                    &mut c.cell.board,
                    &positions,
                    S,
                    self.item,
                    self.rate / g.count as f64,
                    self.policy,
                    Some(self.plan),
                )?;
                drops.extend(positions[..n].iter().map(|p| p.0));
            }
        }
        if !output_fluid {
            let lo = *drops.iter().min()?;
            let hi = *drops.iter().max()?;
            for x in lo..=hi {
                let p = P(x, oy);
                c.cell.board.belt(p, E).ok()?;
                c.cell.board.tag(p, self.item);
            }
            c.outlet(self.item, self.rate, Pin::new(P(hi, oy), E));
        }
        c.details = json!({"recipe":op.recipe,"item":self.item,"rate":self.rate,"centers":centers,
          "count":g.count,"chain":direct,"phase":g.phase,"counter":counter,
          "tracks":tracks.iter().map(|a|&a.items).collect::<Vec<_>>(),
          "pickup_utilization":picks.iter().map(|p|p.peak).fold(0.,f64::max)});
        c.finish().ok()
    }

    fn select(&self) -> Option<Block> {
        let op = &self.plan.processes[self.step];
        let ctrl = self.policy;
        let size = data().machines[&op.machine].size;
        let nmin =
            ((self.runs * ctrl.margin / op.capacity(ctrl.towers) - EPS).ceil() as i32).max(1);
        let base = op
            .inputs
            .iter()
            .filter(|(k, _)| !data().is_fluid(k))
            .map(|(k, q)| (k.clone(), self.runs * q))
            .collect::<Rates>();
        let mut choices = vec![Vec::<&str>::new()];
        if ctrl.direct
            && nmin == 1
            && size <= 5
            && base.len() == op.inputs.len()
            && !data().is_fluid(self.item)
        {
            // Direct candidates tie on many costs. Preserve the prototype's
            // ingredient order when assigning the two machine faces.
            for (k, _) in &data().recipes[&op.recipe].inputs {
                let Some((k, _)) = base.get_key_value(k) else {
                    continue;
                };
                let Some(i) = provider(self.plan, k) else {
                    continue;
                };
                let u = &self.plan.processes[i];
                if data().machines[&u.machine].size == 5
                    && u.outputs.len() == 1
                    && u.inputs.keys().all(|k| data().is_fluid(k))
                {
                    for mut group in choices.clone().into_iter().filter(|v| v.len() < 2) {
                        group.push(k);
                        choices.push(group);
                    }
                }
            }
        }
        choices.sort_by_key(|v| Reverse(v.len()));
        let mut best = None;
        for chain in choices {
            let feed = base
                .iter()
                .filter(|(k, _)| !chain.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), *v))
                .collect::<Rates>();
            let has_liquid = op
                .inputs
                .keys()
                .chain(op.outputs.keys())
                .any(|k| data().is_fluid(k));
            for tracks in tracks(self.plan, &feed, ctrl.lane) {
                let pitch = size
                    + if has_liquid
                        && !tracks.is_empty()
                        && (!data().is_fluid(self.item)
                            || op.inputs.keys().any(|k| data().is_fluid(k)))
                    {
                        3
                    } else {
                        0
                    };
                let high = if chain.is_empty() {
                    (nmin * 3 + 3).max(5)
                } else {
                    1
                };
                let left = if chain.is_empty() || feed.len() == 1 {
                    0
                } else {
                    -6
                };
                let top = i32::from(!chain.is_empty() && size == 3);
                'machine: for count in nmin..=high {
                    for phase in 0..if tracks.len() > 1 { 4 } else { 1 } {
                        let g = Geometry {
                            size,
                            count,
                            pitch,
                            top,
                            left,
                            phase,
                        };
                        let counter = ctrl.counter && tracks.len() > 1;
                        let Some(b) =
                            self.build(&g, &feed, &tracks, &chain, counter).or_else(|| {
                                counter
                                    .then(|| self.build(&g, &feed, &tracks, &chain, false))
                                    .flatten()
                            })
                        else {
                            continue;
                        };
                        let m = &b.cell;
                        let arms = m
                            .board
                            .entities
                            .iter()
                            .filter(|e| e.name.ends_with("inserter"))
                            .count() as f64;
                        let inputs = m.inputs.len() as f64;
                        let area = m.size.area() as f64;
                        let score = match ctrl.objective.as_str() {
                            "area" => area + inputs * 40.,
                            "cost" => m.count as f64 * 8. + arms + inputs * 7.,
                            "inputs" => area + inputs * 55.,
                            "arms" => arms + inputs * 2.2,
                            _ => area + arms * 14. + inputs * 70.,
                        };
                        let risk = (b.details["pickup_utilization"].as_f64().unwrap_or_default()
                            * ctrl.margin
                            - 1.)
                            .max(0.);
                        let key = ((score * 1000.).round() as i64, (risk * 1e6).round() as i64);
                        if best.as_ref().is_none_or(|(k, _)| key < *k) {
                            best = Some((key, b))
                        }
                        break 'machine;
                    }
                }
            }
        }
        best.map(|(_, v)| v)
    }
}

pub(super) fn select(
    plan: &Plan,
    policy: &Policy,
    step: usize,
    item: &str,
    rate: f64,
) -> Option<Block> {
    let runs = needs(plan, step, item, rate);
    if runs <= 0. || !runs.is_finite() {
        return None;
    }
    Order {
        plan,
        policy,
        step,
        item,
        rate,
        runs,
    }
    .select()
}
