//! Parallel recycler pairs eject onto opposite lanes. Commodity collectors
//! expose product pins toward their consumers.

use super::{
    distribution::{Sinks, Split},
    junction::{collect, east, rise, tap},
    packing::{self, Block},
    production::Network,
    rack::Rack,
};
use crate::{
    board::*,
    catalog::{Map, Rates},
    plan::{Answer, Job, Process},
};
use serde_json::json;

pub(super) struct Plant<'a> {
    pub net: Network<'a>,
    pub rows: i32,
    pitch: i32,
    pub beacons: usize,
    first: Rates,
    returns: Vec<Rates>,
    blocks: Vec<Block>,
    pub rack: Rack,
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
                c.balance(&mut sinks, job, rows, &first, projected);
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
            pitch: 0,
            beacons,
            first,
            returns,
            sinks,
            blocks: Vec::new(),
            rack: Rack::default(),
        };
        let mut bounds = Board::default();
        super::stacks::discharge(
            &mut bounds,
            P(0, 0),
            plant.net.root,
            plant.net.feed,
            beacons,
            None,
        )?;
        let (lo, hi) = bounds.bounds();
        let physical = (hi.1 - lo.1).max(plant.sinks.height());
        let mut err = String::new();
        let order = (0..active.len()).collect::<Vec<_>>();
        // A separate unobstructed track per remaining inlet supplies a
        // physical bound on row pitch when no underground passage fits.
        for pitch in physical.max(banks)..=physical + banks - 1 {
            plant.pitch = pitch;
            plant.blocks = active
                .iter()
                .zip(&splits)
                .map(|(group, split)| plant.bank(group, split.as_ref(), N))
                .collect::<Answer<_>>()?;
            match Rack::pack(&plant.blocks, &order, rows, pitch, plant.net.feed) {
                Ok(rack) => {
                    plant.rack = rack;
                    return Ok(plant);
                }
                Err(failure) => err = failure,
            }
        }
        Err(err)
    }
    pub fn arrange(&mut self, graph: &crate::synthesis::Graph, offsets: &[P], edge: i32) {
        use super::ordering::{self, Origin};
        let origins = self
            .blocks
            .iter()
            .map(|b| Origin {
                width: b.board.bounds().1 .0 + 1,
                exits: &b.exits,
            })
            .collect::<Vec<_>>();
        let order = ordering::arrange(&origins, graph, offsets, edge, self.rows);
        if order.iter().copied().eq(0..self.blocks.len()) {
            return;
        }
        if let Ok(rack) = Rack::pack(&self.blocks, &order, self.rows, self.pitch, self.net.feed) {
            self.rack = rack;
        }
    }
    pub fn sources(&self, clearance: i32) -> crate::placement::Sources {
        let (lo, hi) = self.rack.board.bounds();
        let mut outlets = crate::placement::Sources {
            size: P(self.rack.width, hi.1 - lo.1 + 1),
            ..Default::default()
        };
        for (item, points) in &self.rack.ports {
            outlets.ports.insert(
                item.clone(),
                points
                    .iter()
                    .map(|p| Pin::new(P(p.0 - self.rack.width - 1, clearance), N))
                    .collect(),
            );
        }
        outlets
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
                let base = start.step(d ^ 2, row * self.pitch);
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
            let y = start.1 - sign * 12;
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
                let base = start.step(d ^ 2, row * self.pitch);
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
