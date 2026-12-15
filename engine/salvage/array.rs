//! Parallel recycler pairs eject onto opposite lanes. Commodity collectors
//! run across the pairs and rise to a common set of eastbound buses.

use super::{
    junction::{collect, east, rise, tap},
    overflow,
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

struct Split {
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
        Some(Self {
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

pub(super) struct Plant<'a> {
    pub net: Network<'a>,
    pub rows: i32,
    pub banks: i32,
    pub beacons: usize,
    first: Rates,
    returns: Vec<Rates>,
    active: Vec<Vec<usize>>,
    widths: Vec<i32>,
    splits: Vec<Option<Split>>,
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
        for (_, op) in &net.branches {
            let q = (2. * op.capacity(0)).min(2. * crate::inserters::throughput(BULK, "feed"));
            let rate = q
                .min(crate::catalog::data().belt_rate(net.feed) * 0.5)
                .min(240. / op.outputs.values().sum::<f64>());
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
        let banks = (banks.max((total / 10.).ceil()) as i32).max(1);
        let rows = (total / banks as f64).ceil() as i32;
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
        let splits = active
            .iter()
            .zip(&target)
            .map(|(group, draw)| Split::plan(&net, &first, group, rows, draw))
            .collect::<Vec<_>>();
        let mut sinks = Sinks::default();
        let mut widths = Vec::new();
        for (group, split) in active.iter().zip(&splits) {
            let (end, mut width) = if let Some(c) = split {
                let end = 11 + 2 * (c.direct.len() + group.len() - 1) as i32;
                (
                    end,
                    (14 + sinks.size(&c.waste, job, true)?.0)
                        .max(end + sinks.size(&c.residue, job, true)?.0),
                )
            } else {
                let end = 10 + 2 * (net.direct.len() + group.len()) as i32;
                (end, end + sinks.size(&first, job, true)?.0)
            };
            let mut last = end + 6;
            for &i in group {
                let op = net.branches[i].1;
                let used = op
                    .outputs
                    .keys()
                    .filter(|k| net.factory.inputs_s.contains_key(*k))
                    .count() as i32;
                last += used * 4;
                let extra = if op.outputs.len() > 1 {
                    sinks.size(&returns[i], job, false)?.0
                } else {
                    0
                };
                width = width.max(last + extra);
            }
            widths.push(width + 1);
        }
        Ok(Self {
            net,
            rows,
            banks,
            beacons,
            first,
            returns,
            active,
            widths,
            splits,
            sinks,
        })
    }
    pub fn pitch(&self) -> i32 {
        self.banks + 15
    }
    pub fn total_width(&self) -> i32 {
        self.widths.iter().sum()
    }
    pub fn head(&self) -> i32 {
        self.active
            .iter()
            .zip(&self.splits)
            .map(|(x, s)| x.len() as i32 * 12 + if s.is_some() { 13 } else { 0 })
            .max()
            .unwrap_or_default()
            + 7
    }
    pub fn positions(&self, first_y: i32) -> Vec<i32> {
        (0..self.rows)
            .flat_map(|row| {
                (0..self.banks)
                    .map(move |i| first_y + row * self.pitch() + if i == 0 { 0 } else { 7 + i })
            })
            .collect()
    }
    pub fn build(&self, b: &mut Board, start: P) -> Answer<Map<Vec<P>>> {
        let mut ports = Map::<Vec<P>>::new();
        for row in 0..self.rows {
            let y = start.1 + row * self.pitch();
            for i in 1..self.banks {
                let col = start.0 + self.widths[..i as usize].iter().sum::<i32>();
                east(b, y + 7 + i, start.0, col, self.net.feed)?;
                let start_turn = P(col, y + 7 + i);
                b.belt(start_turn, N)?;
                b.tag(start_turn, self.net.feed);
                for row in (y + 8..y + 7 + i).rev() {
                    let p = P(col, row);
                    b.belt(p, N)?;
                    b.tag(p, self.net.feed);
                }
                let a = P(col, y + 7);
                let z = P(col, y + 1);
                b.underground(a, z, N, 1)?;
                b.tag(a, self.net.feed);
                b.tag(z, self.net.feed);
            }
        }
        for i in 0..self.banks {
            self.bank(
                b,
                start + P(self.widths[..i as usize].iter().sum::<i32>(), 0),
                &self.active[i as usize],
                self.splits[i as usize].as_ref(),
                &mut ports,
            )?;
        }
        Ok(ports)
    }
    fn bank(
        &self,
        b: &mut Board,
        start: P,
        group: &[usize],
        split: Option<&Split>,
        ports: &mut Map<Vec<P>>,
    ) -> Answer<()> {
        let net = &self.net;
        let mut output = Map::<P>::new();
        let (entry, lift) = if let Some(c) = split {
            let mut last = None;
            let high = net.branches[c.target].0;
            for row in (0..self.rows).rev() {
                let base = start + P(0, row * self.pitch());
                let end = super::stacks::discharge(
                    b,
                    base,
                    net.root,
                    net.feed,
                    self.beacons,
                    Some(&c.owners),
                )?;
                self.sinks.place(b, end, &c.waste, true)?;
                let q = base + P(12, 0);
                let pin = collect(b, q, high)?;
                if let Some(lo) = output.insert(high.into(), pin) {
                    rise(b, lo - P(0, 1), pin.1 + 5, high)?
                }
                let join = base + P(10, -7);
                if let Some(low) = last {
                    rise(b, low - P(0, 1), base.1 + 6, "")?;
                    b.underground(base + P(10, 5), base + P(10, -6), N, 1)?;
                    b.add(
                        super::junction::SPLITTER,
                        join,
                        N,
                        json!({"output_priority":"right"}),
                    )?;
                } else {
                    b.belt(join - P(1, 0), E)?;
                    b.belt(join, N)?;
                }
                last = Some(join);
            }
            let y = start.1 - 13;
            rise(b, start + P(10, -8), y + 1, "")?;
            let mut x = start.0 + 11;
            east(b, y, start.0 + 10, x, "")?;
            for k in c.direct.iter().map(String::as_str).chain(
                group
                    .iter()
                    .rev()
                    .filter(|&&i| i != c.target)
                    .map(|&i| net.branches[i].0),
            ) {
                east(b, y, x, x + 2, "")?;
                output.insert(k.to_string(), collect(b, P(x, y), k)?);
                x += 2;
            }
            self.sinks.place(b, P(x, y), &c.residue, true)?;
            (x, 13)
        } else {
            for row in (0..self.rows).rev() {
                let base = start + P(0, row * self.pitch());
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
                    let pin = collect(b, pos, k)?;
                    if let Some(lower) = output.insert(k.into(), pin) {
                        rise(b, lower - P(0, 1), pin.1 + 5, k)?;
                    }
                    pos.0 += 2;
                }
                self.sinks.place(b, pos, &self.first, true)?;
            }
            (
                start.0 + 10 + 2 * (net.direct.len() + group.len()) as i32,
                0,
            )
        };
        let mut first = entry + 6;
        for (j, &i) in group.iter().enumerate() {
            let (k, op) = net.branches[i];
            let pin = output
                .remove(k)
                .ok_or_else(|| format!("缺少回收原料 {k}"))?;
            let y = start.1 - lift - 12 * (j as i32 + 1);
            rise(b, pin - P(0, 1), y + 1, k)?;
            east(b, y, pin.0, entry, k)?;
            let pos = pair(b, P(entry, y), op, k, 0)?;
            east(b, y, pos.0, first, "")?;
            for product in op
                .outputs
                .keys()
                .filter(|k| net.factory.inputs_s.contains_key(*k))
            {
                let join = if op.outputs.len() == 1 {
                    east(b, y, first, first + 3, product)?;
                    let q = P(first + 3, y);
                    b.belt(q, N)?;
                    b.tag(q, product);
                    q
                } else {
                    tap(b, P(first, y), product)?
                };
                output.insert(product.clone(), join);
                first += 4;
            }
            if op.outputs.len() > 1 {
                self.sinks.place(b, P(first, y), &self.returns[i], false)?;
            }
        }
        for (k, p) in output {
            ports.entry(k).or_default().push(p);
        }
        Ok(())
    }
}

fn pair(b: &mut Board, base: P, op: &Process, k: &str, beacons: usize) -> Answer<P> {
    east(b, base.1, base.0, base.0 + 3, k)?;
    for side in [-1, 1] {
        let d = if side < 0 { S } else { N };
        b.machine(op, base + P(3, if side < 0 { -2 } else { 3 }), E)?;
        for x in 1..=2 {
            let p = base + P(x, side);
            b.add(BULK, p, d, json!({}))?;
            b.tag(p, k);
        }
        for j in 0..beacons {
            b.beacon(base + P(2 + j as i32 * 3, side * if j == 2 { 6 } else { 5 }))?;
        }
        for i in 1..=if side < 0 { 3 } else { 2 } {
            b.belt(base + P(5, side * i), d)?;
        }
    }
    b.belt(base + P(5, 0), E)?;
    Ok(base + P(6, 0))
}
