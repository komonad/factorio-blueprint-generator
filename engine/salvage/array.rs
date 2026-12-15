//! Parallel recycler pairs eject onto opposite lanes. Commodity collectors
//! expose product pins toward their consumers.

use super::{
    junction::{collect, east, rise, tap},
    overflow,
    packing::{self, Block},
    production::Network,
};
use crate::{
    board::*,
    catalog::{Map, Rates},
    plan::{Answer, Job, Process},
};
use serde_json::json;

type Feed = (bool, Vec<(String, u64)>);

/// Reuse complete circuits only within a single job and loadout.
#[derive(Default)]
struct Sinks(std::collections::BTreeMap<Feed, (Board, P)>);

impl Sinks {
    fn key(rates: &Rates, stacked: bool) -> Feed {
        (
            stacked,
            rates
                .iter()
                .map(|(k, v)| (k.clone(), v.to_bits()))
                .collect(),
        )
    }
    fn size(&mut self, rates: &Rates, job: &Job, stacked: bool) -> Answer<P> {
        let key = Self::key(rates, stacked);
        if let Some((_, size)) = self.0.get(&key) {
            return Ok(*size);
        }
        let mut unit = Board::default();
        let add = if stacked {
            overflow::stacked_build
        } else {
            overflow::build
        };
        let size = add(&mut unit, P(0, 0), rates, job)?;
        self.0.insert(key, (unit, size));
        Ok(size)
    }
    fn place(&self, b: &mut Board, start: P, rates: &Rates, stacked: bool) -> Answer<()> {
        let (module, _) = self
            .0
            .get(&Self::key(rates, stacked))
            .ok_or("缺少余料处理单元")?;
        b.append(module, start)
    }
}

/// Estimate missed stacks while one hand returns and its partner fills.
/// A mixed belt carries bursts. With Poisson arrivals N in one swing
/// the exposed loss is E[max(N - hand, 0)] stacks per swing.
fn captured(rate: f64, hand: usize, service: f64) -> f64 {
    if rate <= 0. || hand == 0 || service <= 0. {
        return 0.;
    }
    let mean = rate * hand as f64 / service;
    let mut probability = (-mean).exp();
    let mut taken = hand as f64;
    for n in 0..hand {
        taken -= (hand - n) as f64 * probability;
        probability *= mean / (n + 1) as f64;
    }
    (taken * service / hand as f64).clamp(0., rate)
}

struct Split {
    protect: std::collections::BTreeSet<String>,
    direct: Vec<String>,
    owners: Map<usize>,
    target: usize,
    waste: Rates,
    residue: Rates,
}
impl Split {
    fn plan(
        net: &Network<'_>,
        first: &Rates,
        group: &[usize],
        rows: i32,
        draw: &Rates,
        utilization: f64,
    ) -> Option<Self> {
        let target = group.iter().copied().max_by(|&i, &j| {
            net.branches[i]
                .1
                .runs_s
                .total_cmp(&net.branches[j].1.runs_s)
        })?;
        let high = net.branches[target].0;
        let mut owners = Map::new();
        let mut waste = Rates::new();
        let mut residue = Rates::new();
        let mut load = [0.; 3];
        for (k, &q) in first {
            let category = if k == high {
                0
            } else if draw.contains_key(k) {
                2
            } else {
                1
            };
            owners.insert(k.clone(), 2 - category);
            load[category] += q;
            let take = draw.get(k).copied().unwrap_or(0.);
            if category == 2 {
                residue.insert(k.clone(), (q * rows as f64 - take * 0.9).max(q * 0.10));
            } else {
                let take = if category == 0 {
                    take / f64::from(rows)
                } else {
                    0.
                };
                waste.insert(k.clone(), (q - take * 0.9).max(q * 0.25));
            }
        }
        let hand = crate::inserters::throughput(STACK, "extract");
        let full = crate::catalog::data().belt_rate(high);
        if load.iter().any(|&q| q <= 0. || q > 2. * hand)
            || load[2] * rows as f64 > full
            || load[0] + load[1] > full
        {
            return None;
        }
        let protect = draw
            .iter()
            .filter(|(k, need)| {
                let available = first[*k] * rows as f64 * utilization;
                captured(available, crate::inserters::hand_capacity(STACK) / 4, hand) < **need
            })
            .map(|(k, _)| k.clone())
            .collect();
        Some(Self {
            protect,
            direct: net
                .direct
                .iter()
                .filter(|k| draw.contains_key(*k))
                .cloned()
                .collect(),
            owners,
            target,
            waste,
            residue,
        })
    }
}

impl Split {
    fn balance(
        &mut self,
        sinks: &mut Sinks,
        job: &Job,
        rows: i32,
        first: &Rates,
        projected: i32,
    ) -> Answer<()> {
        let cap = crate::catalog::data().belt_rate(self.owners.first_key_value().unwrap().0);
        let mut space = cap
            - self
                .residue
                .keys()
                .map(|k| first[k] * rows as f64)
                .sum::<f64>();
        let hand = crate::inserters::throughput(STACK, "extract") * 2.;
        space = space.min(hand * rows as f64 - (cap - space));
        let mut movable = self
            .owners
            .iter()
            .filter_map(|(k, &i)| {
                let amount = first[k] * rows as f64;
                (i == 1 && amount <= space).then_some((k.clone(), amount))
            })
            .collect::<Vec<_>>();
        movable.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut best = None;
        let mut chosen = Vec::new();
        let mut stack = vec![(0, space, Vec::<usize>::new())];
        while let Some((index, free, items)) = stack.pop() {
            let mut waste = self.waste.clone();
            let mut residue = self.residue.clone();
            for &j in &items {
                let (k, q) = &movable[j];
                waste.remove(k);
                residue.insert(k.clone(), *q);
            }
            if let (Ok(w), Ok(r)) = (
                sinks.size(&waste, job, true),
                sinks.size(&residue, job, true),
            ) {
                let width = (14 + w.0).max(projected + r.0);
                let terms = rows * w.0 + r.0;
                let key = (width, terms, items.len());
                if best.is_none_or(|old| key < old) {
                    best = Some(key);
                    chosen = items.clone();
                }
            }
            for (j, (_, q)) in movable.iter().enumerate().skip(index) {
                if *q <= free {
                    let mut next = items.clone();
                    next.push(j);
                    stack.push((j + 1, free - *q, next));
                }
            }
        }
        for j in chosen {
            let (k, q) = &movable[j];
            self.waste.remove(k);
            self.residue.insert(k.clone(), *q);
            self.owners.insert(k.clone(), 0);
        }
        Ok(())
    }
}

pub(super) struct Plant<'a> {
    pub net: Network<'a>,
    pub rows: i32,
    pub banks: i32,
    pub faces: i32,
    pub beacons: usize,
    first: Rates,
    returns: Vec<Rates>,
    blocks: Vec<Block>,
    offsets: Vec<i32>,
    width: i32,
    heads: [i32; 2],
    sinks: Sinks,
}

fn products(op: &Process, rate: f64) -> Rates {
    op.outputs
        .iter()
        .map(|(k, q)| (k.clone(), q * rate))
        .collect()
}

impl<'a> Plant<'a> {
    pub fn new(job: &Job, net: Network<'a>, _trial: usize) -> Answer<Self> {
        let beacons = if job.beacons { 2 } else { 0 };
        let take = net.machine_rate(beacons);
        let capacity = take * job.utilization.min(0.95);
        let total = (net.root.runs_s / capacity).ceil().max(1.);
        let mut banks = 1.;
        let mut returns = Vec::new();
        for (feed, op) in &net.branches {
            let supply = crate::catalog::data().belt_rate(feed);
            let hands = 2. * crate::inserters::throughput(STACK, "extract");
            let rate = (2. * op.capacity(0))
                .min(4. * crate::inserters::throughput(BULK, "feed"))
                .min(supply)
                .min(hands)
                .min(hands.min(supply) / op.outputs.values().sum::<f64>());
            banks = f64::max(
                banks,
                (op.runs_s / (rate * job.utilization.min(0.93))).ceil(),
            );
            returns.push(products(op, rate));
        }
        if !total.is_finite()
            || total + net.branches.len() as f64 * banks > crate::fabric::GRID_TILES as f64 / 8.
        {
            return Err("回收机占地超出可用布局网格".into());
        }
        let min_banks = banks as i32;
        let pairs = total as i32;
        let (banks, rows) = (1..=10.min(pairs))
            .map(|rows| (min_banks.max((pairs + rows - 1) / rows), rows))
            .min_by_key(|&(banks, rows)| (banks * rows, banks))
            .unwrap();
        let first = products(net.root, take);
        let mut active = vec![Vec::new(); banks as usize];
        let mut target = vec![Rates::new(); banks as usize];
        for (i, (&(feed, op), rates)) in net.branches.iter().zip(&mut returns).enumerate() {
            let (k, amount) = op.outputs.first_key_value().unwrap();
            let supply = first[feed] * rows as f64;
            let cap = (rates[k] / amount).min(supply);
            let n = (op.runs_s / (cap * job.utilization.min(0.93)))
                .ceil()
                .max(1.) as usize;
            if n > active.len() {
                return Err(format!("回收支路的取料上限不足 · {feed}"));
            }
            for (item, q) in rates.iter_mut() {
                let available = cap * op.outputs[item];
                let demand = net.factory.inputs_s.get(item).copied().unwrap_or_default() / n as f64;
                *q = available - 0.9 * demand.min(available);
            }
            let n = if op.outputs.len() == 1 {
                active.len()
            } else {
                n
            };
            let mut candidates = (0..active.len()).collect::<Vec<_>>();
            candidates.sort_by_key(|&a| (active[a].len(), std::cmp::Reverse(a)));
            for id in candidates.into_iter().take(n) {
                active[id].push(i);
                target[id].insert(
                    feed.into(),
                    if op.outputs.len() == 1 {
                        op.runs_s / n as f64
                    } else {
                        cap
                    },
                );
            }
        }
        // Allocate collector faces before sizing any sink. Reducing the number of
        // origins shifts a material to the local waste stream at the other origins.
        let mut needed = net
            .direct
            .iter()
            .map(|k| {
                let supply = first[k] * rows as f64;
                let need = net.factory.inputs_s[k];
                let n = (need / (supply * job.utilization.min(0.9)))
                    .ceil()
                    .clamp(1., banks as f64) as usize;
                (n, k, need)
            })
            .collect::<Vec<_>>();
        needed.sort_by_key(|&(n, k, _)| (std::cmp::Reverse(n), k));
        for (n, k, q) in needed {
            let mut choices = (0..target.len()).collect::<Vec<_>>();
            choices.sort_by(|&i, &j| {
                let flow = |id: usize| target[id].keys().map(|key| first[key]).sum::<f64>();
                flow(i).total_cmp(&flow(j)).then(i.cmp(&j))
            });
            for i in choices.into_iter().take(n) {
                target[i].insert(k.clone(), q / n as f64);
            }
        }
        let mut splits = active
            .iter()
            .zip(&target)
            .map(|(group, draw)| Split::plan(&net, &first, group, rows, draw, capacity / take))
            .collect::<Vec<_>>();
        let mut sinks = Sinks::default();
        for (group, split) in active.iter().zip(&mut splits) {
            if let Some(c) = split {
                let taps = c.direct.iter().filter(|k| c.protect.contains(*k)).count();
                let projected = 11 + (c.direct.len() + group.len() - 1 + 3 * taps) as i32;
                c.balance(&mut sinks, job, rows, &first, projected)?;
                sinks.size(&c.waste, job, true)?;
                sinks.size(&c.residue, job, true)?;
            } else {
                sinks.size(&first, job, true)?;
            }
            for &i in group {
                if net.branches[i].1.outputs.len() > 1 {
                    sinks.size(&returns[i], job, true)?;
                }
            }
        }
        let mut plant = Self {
            net,
            rows,
            banks,
            faces: 1,
            beacons,
            first,
            returns,
            sinks,
            blocks: Vec::new(),
            offsets: Vec::new(),
            width: 0,
            heads: [0; 2],
        };
        let mut far = [0; 2];
        for (i, (group, split)) in active.iter().zip(&splits).enumerate() {
            let face = i % plant.faces as usize;
            let d = if face == 0 { N } else { S };
            let block = plant.bank(group, split.as_ref(), d)?;
            let x = far[face];
            far[face] = x + block.board.bounds().1 .0 + 2;
            plant.width = plant.width.max(far[face]);
            plant.heads[face] = plant.heads[face].max(block.depth(d) + 1);
            plant.offsets.push(x);
            plant.blocks.push(block);
        }
        plant.width -= 2;
        Ok(plant)
    }
    pub fn arrange(&mut self, graph: &crate::synthesis::Graph, offsets: &[P], edge: i32) {
        use super::ordering::{self, Origin};
        if self.faces != 1 || self.blocks.len() < 2 {
            return;
        }
        let origins = self
            .blocks
            .iter()
            .map(|b| Origin {
                width: b.board.bounds().1 .0 + 2,
                exits: &b.exits,
            })
            .collect::<Vec<_>>();
        let order = ordering::arrange(&origins, graph, offsets, edge, self.rows);
        let mut x = 0;
        for (&id, offset) in order.iter().zip(&mut self.offsets) {
            *offset = x;
            x += origins[id].width;
        }
        let mut old = std::mem::take(&mut self.blocks);
        self.blocks = order
            .into_iter()
            .map(|i| std::mem::take(&mut old[i]))
            .collect();
    }
    fn columns(&self) -> i32 {
        (self.banks + self.faces - 1) / self.faces
    }
    fn pitch(&self) -> i32 {
        13
    }
    pub fn sources(&self, clearance: i32) -> crate::placement::Sources {
        let mut outlets = crate::placement::Sources {
            size: P(
                self.width,
                self.heads.iter().sum::<i32>() + self.faces * self.pitch() * self.rows,
            ),
            ..Default::default()
        };
        for (i, block) in self.blocks.iter().enumerate() {
            let (_, _, dir) = self.origin(i as i32 % self.faces, 0);
            let y = if dir == N { clearance } else { -clearance - 1 };
            for (item, p) in &block.exits {
                let x = p.0 + self.offsets[i] - self.width - 1;
                outlets
                    .ports
                    .entry(item.clone())
                    .or_default()
                    .push(Pin::new(P(x, y), dir));
            }
        }
        outlets
    }

    pub fn total_width(&self) -> i32 {
        self.width
    }
    pub fn top(&self) -> i32 {
        if self.faces == 1 {
            0
        } else {
            self.pitch() * (self.rows - 1) + self.columns() + 7 + self.heads[1]
        }
    }
    fn origin(&self, face: i32, height: i32) -> (i32, i32, u8) {
        if face == 0 {
            (self.top() + height + self.heads[0], 1, N)
        } else {
            (self.top() - self.heads[1], -1, S)
        }
    }
    pub fn build(&self, b: &mut Board, height: i32) -> Answer<(Map<Vec<P>>, Vec<i32>)> {
        let mut ports = Map::new();
        let x = 0;
        for i in 0..self.banks {
            let (line, _, _) = self.origin(i % self.faces, height);
            let block = &self.blocks[i as usize];
            let at = P(x + self.offsets[i as usize], line);
            b.append(&block.board, at)?;
            for (k, &p) in &block.exits {
                ports.entry(k.clone()).or_insert_with(Vec::new).push(p + at);
            }
        }
        let mut slots = Vec::new();
        let k = self.net.feed;
        for face in 0..self.faces {
            let (line, s, _) = self.origin(face, height);
            for row in 0..self.rows {
                let y = line + s * row * self.pitch();
                let mut last = 0;
                for i in (face..self.banks).step_by(self.faces as usize) {
                    let end = x + self.offsets[i as usize];
                    if i == face {
                        east(b, y, x - 1, end, k)?;
                        slots.push(y);
                        continue;
                    }
                    let target = P(end - 1, y);
                    let tail = target - P(1, 0);
                    if let Some(&idx) = b.occ.get(&tail) {
                        let belt = &b.entities[idx];
                        if belt.name == TURBO && belt.d == E {
                            b.entities[idx].d = N;
                            b.reserved.remove(&target);
                        }
                    }
                    let (offset, route) = (last + 1..self.pitch())
                        .find_map(|offset| {
                            let from = P(x - 1, y + s * offset);
                            let route = super::junction::path(b, from, end - x, E)?;
                            let turn = super::junction::path(
                                b,
                                P(end - 1, from.1),
                                offset,
                                if s == 1 { N } else { S },
                            )?;
                            Some((offset, (route, turn)))
                        })
                        .ok_or_else(|| {
                            format!("回收进料行无法穿过第 {i} 组 · 行 {row} 末带 {last}")
                        })?;
                    let turn = y + s * offset;
                    super::junction::draw(b, &route.0, k, E)?;
                    super::junction::draw(b, &route.1, k, if s == 1 { N } else { S })?;
                    east(b, y, end - 1, end, k)?;
                    slots.push(turn);
                    last = offset;
                }
            }
        }
        slots.sort();
        for points in ports.values_mut() {
            points.sort();
        }
        Ok((ports, slots))
    }
    fn bank(&self, group: &[usize], split: Option<&Split>, d: u8) -> Answer<Block> {
        let mut unit = Block::default();
        let b = &mut unit.board;
        let start = P(0, 0);
        let net = &self.net;
        let sign = if d == N { 1 } else { -1 };
        let mut output = Map::<P>::new();
        if let Some(c) = split {
            let mut last: Option<P> = None;
            let high = net.branches[c.target].0;
            for row in (0..self.rows).rev() {
                let base = start.step(d ^ 2, row * self.pitch());
                let end = super::stacks::discharge(
                    b,
                    base,
                    net.root,
                    net.feed,
                    self.beacons,
                    Some(&c.owners),
                )?;
                self.sinks.place(b, end, &c.waste, true)?;
                let turn = base + P(9, 0);
                b.belt(turn, d)?;
                b.underground(turn.step(d, 1), turn.step(d, 6), d, 1)?;
                let q = base + P(11, 0);
                let outlet = q.step(d, 3);
                b.add(
                    super::junction::SPLITTER,
                    q + P(0, i32::from(d == S)),
                    E,
                    json!({"output_priority":if d==N{"left"}else{"right"}}),
                )?;
                let next = q + P(1, 0);
                b.belt(next.step(d, 1), d)?;
                if let Some(lo) = output.insert(high.into(), outlet) {
                    rise(b, lo.step(d, 1), q.1 + sign * 2, high, d)?;
                    b.underground(q.step(d ^ 2, 1), q.step(d, 2), d, 1)?;
                    b.belt(next.step(d, 2), d)?;
                    b.belt(next.step(d, 3), W)?;
                    b.belt(outlet, d)?;
                } else {
                    b.belt(next.step(d, 2), W)?;
                    b.belt(q.step(d, 2), d)?;
                    b.belt(outlet, d)?;
                }
                b.tag(outlet, high);
                let join = base + P(10, -7 * sign);
                if let Some(low) = last {
                    rise(b, low.step(d, 1), join.1 + sign, "", d)?;
                    b.add(
                        super::junction::SPLITTER,
                        join,
                        d,
                        json!({"output_priority":if d==N{"right"}else{"left"}}),
                    )?;
                } else {
                    b.belt(join - P(1, 0), E)?;
                    b.belt(join, d)?;
                }
                last = Some(join);
            }
            let y = start.1 - sign * 13;
            rise(b, start + P(10, -8 * sign), y + sign, "", d)?;
            let mut x = start.0 + 11;
            east(b, y, start.0 + 10, x, "")?;
            for k in c.direct.iter().map(String::as_str).chain(
                group
                    .iter()
                    .rev()
                    .filter(|&&i| i != c.target)
                    .map(|&i| net.branches[i].0),
            ) {
                if c.protect.contains(k) && net.factory.inputs_s.contains_key(k) {
                    output.insert(k.to_string(), tap(b, P(x, y), k, d)?);
                    x += 4;
                } else {
                    east(b, y, x, x + 1, "")?;
                    output.insert(k.to_string(), collect(b, P(x, y), k, d)?);
                    x += 1;
                }
            }
            self.sinks.place(b, P(x, y), &c.residue, true)?;
        } else {
            for row in (0..self.rows).rev() {
                let base = start.step(d ^ 2, row * self.pitch());
                let mut pos =
                    super::stacks::discharge(b, base, net.root, net.feed, self.beacons, None)?;
                east(b, base.1, pos.0, pos.0 + 1, "")?;
                pos.0 += 1;
                for k in net
                    .direct
                    .iter()
                    .map(String::as_str)
                    .chain(group.iter().rev().map(|&i| net.branches[i].0))
                {
                    east(b, base.1, pos.0, pos.0 + 2, "")?;
                    let pin = collect(b, pos, k, d)?;
                    if let Some(lower) = output.insert(k.into(), pin) {
                        rise(b, lower.step(d, 1), pin.1 + sign * 5, k, d)?;
                    }
                    pos.0 += 2;
                }
                self.sinks.place(b, pos, &self.first, true)?;
            }
        }
        unit.exits = output;
        unit.seal();
        for &i in group {
            if split.is_some_and(|s| s.target != i) {
                continue;
            }
            let forward = self.branch(i, d)?;
            let mut back = self.branch(i, d ^ 2)?;
            back.reverse();
            packing::place(&mut unit, [forward, back], net.branches[i].0, d)?;
        }
        Ok(unit)
    }

    pub fn processors(
        &self,
        graph: &mut crate::synthesis::Graph,
        inputs: &mut Rates,
    ) -> Answer<()> {
        use crate::synthesis::{Block as ProcessBlock, Endpoint};
        for (i, &(k, op)) in self.net.branches.iter().enumerate() {
            let n = self
                .blocks
                .iter()
                .filter(|b| b.exits.contains_key(k))
                .count();
            if n == 0 {
                continue;
            }
            inputs.insert(k.into(), op.runs_s);
            for item in op.outputs.keys() {
                inputs.remove(item);
            }
            for _ in 0..n {
                let mut block = ProcessBlock::new("recovery", 0);
                let branch = self.branch(i, N)?;
                block.cell.board = branch.board;
                block.inlet(k, op.runs_s / n as f64, Pin::new(P(0, 0), E), false);
                for (product, p) in branch.exits {
                    block.outlet(
                        &product,
                        self.net.factory.inputs_s[&product] / n as f64,
                        Pin::new(p, N),
                    );
                }
                let owner = graph.blocks.len();
                graph
                    .supply
                    .extend((0..block.cell.outputs.len()).map(|port| Endpoint { owner, port }));
                graph.blocks.push(block.finish()?);
                graph.external.push(Endpoint { owner, port: 0 });
            }
        }
        Ok(())
    }

    fn branch(&self, i: usize, d: u8) -> Answer<Block> {
        let (k, op) = self.net.branches[i];
        let mut unit = Block::default();
        let b = &mut unit.board;
        let mut to = pair(b, P(0, 0), op, k)?;
        for product in op
            .outputs
            .keys()
            .filter(|k| self.net.factory.inputs_s.contains_key(*k))
        {
            let pin = if op.outputs.len() == 1 {
                b.belt(to, d)?;
                b.tag(to, product);
                to
            } else {
                tap(b, to, product, d)?
            };
            unit.exits.insert(product.clone(), pin);
            to.0 += 4;
        }
        if op.outputs.len() > 1 {
            self.sinks.place(b, to, &self.returns[i], true)?;
        }
        unit.seal();
        Ok(unit)
    }
}

fn pair(b: &mut Board, base: P, op: &Process, k: &str) -> Answer<P> {
    east(b, base.1, base.0, base.0 + 3, k)?;
    for side in [-1, 1] {
        let d = if side < 0 { S } else { N };
        let at = base + P(3, if side < 0 { -2 } else { 3 });
        b.machine(op, at, E)?;
        for x in 1..=2 {
            let p = base + P(x, side);
            b.add(BULK, p, d, json!({}))?;
            b.tag(p, k);
        }
        let chute = at + P(2, -1);
        let bin = b.add("steel-chest", chute, N, json!({}))?;
        let tip = chute + P(1, 0);
        if op.outputs.len() == 1 {
            b.add(STACK, tip, W, json!({}))?;
        } else {
            let bias = b.add(
                "constant-combinator",
                tip - P(0, side),
                N,
                super::stacks::bias(op),
            )?;
            let arm = b.add(
                STACK,
                tip,
                W,
                json!({"use_filters":true,"control_behavior":{"circuit_set_filters":true}}),
            )?;
            b.wire(bin, arm, 1);
            b.wire(bias, arm, 2);
        }
        for product in op.outputs.keys() {
            b.tag(chute, product);
            b.tag(tip, product);
        }
        for i in 1..=(chute.1 - base.1).abs() {
            b.belt(base + P(7, side * i), d)?;
        }
    }
    b.belt(base + P(7, 0), E)?;
    Ok(base + P(8, 0))
}
