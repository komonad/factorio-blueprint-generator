//! Opposite faces of a receiver can accept unrelated solid intermediates.
//! Derive station sizes from service rates before trying machine orientations.
use super::*;
use crate::{catalog::Rates, geometry::fluid_sockets};

#[derive(Clone)]
struct Unit {
    step: usize,
    side: i32,
    work: f64,
    feed: Rates,
    item: String,
}

impl Unit {
    fn new(plan: &Plan, id: usize, name: &str, quantity: f64) -> Option<Self> {
        let op = &plan.processes[id];
        let side = data().machines[&op.machine].size;
        if op.outputs.len() != 1
            || side < 3
            || side % 2 == 0
            || data().is_fluid(name)
            || op.inputs.contains_key(name)
        {
            return None;
        }
        let work = needs(plan, id, name, quantity);
        let feed = op
            .inputs
            .iter()
            .filter(|(k, _)| !data().is_fluid(k))
            .map(|(k, v)| (k.clone(), v * work))
            .collect();
        Some(Self {
            step: id,
            side,
            work,
            feed,
            item: name.into(),
        })
    }

    /// The exposed side has room for the feed belt above or the discharge
    /// belt below. A direct connection occupies each interior vertical face.
    fn faces(&self, plan: &Plan, discharge: bool) -> Option<Vec<Face>> {
        let op = &plan.processes[self.step];
        let mut faces = Vec::new();
        for d in 0..4 {
            let sockets = fluid_sockets(&op.machine, &op.recipe, d).ok()?;
            if sockets.is_empty() {
                return Some(vec![Face {
                    d,
                    sockets,
                    ports: Vec::new(),
                }]);
            }
            if sockets
                .iter()
                .any(|s| !s.inlet || s.direction != N && (discharge || s.direction != S))
            {
                continue;
            }
            let mut options = vec![Vec::new()];
            for socket in sockets.iter().filter(|s| s.primary) {
                let mut next = Vec::new();
                for (index, _) in sockets
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.fluid == socket.fluid)
                {
                    for previous in &options {
                        let mut ports = previous.clone();
                        ports.push(index);
                        next.push(ports)
                    }
                }
                options = next;
            }
            for ports in options {
                faces.push(Face {
                    d,
                    sockets: sockets.clone(),
                    ports,
                });
            }
        }
        (!faces.is_empty()).then_some(faces)
    }

    fn place(
        &self,
        block: &mut Block,
        plan: &Plan,
        left: i32,
        share: f64,
        face: &Face,
    ) -> Option<P> {
        let center = P(left + self.side / 2, self.side / 2);
        block
            .machine(plan, self.step, center, face.d, self.work * share)
            .ok()?;
        let b = &mut block.cell.board;
        for s in &face.sockets {
            let at = center + P(s.dx, s.dy);
            if b.openings
                .insert(at, s.fluid.clone())
                .is_some_and(|old| old != s.fluid)
            {
                return None;
            }
            b.faces.push((at, s.direction, s.fluid.clone()));
        }
        for &port in &face.ports {
            let s = &face.sockets[port];
            let at = center + P(s.dx, s.dy);
            b.pipe(at, &s.fluid).ok()?;
            b.pipe(at.step(s.direction, 1), &s.fluid).ok()?;
        }
        Some(center)
    }
}

struct Face {
    d: u8,
    sockets: Vec<crate::geometry::Socket>,
    ports: Vec<usize>,
}

struct Pattern<'a> {
    plan: &'a Plan,
    policy: &'a Policy,
    qty: f64,
    units: [Unit; 3],
    input: Rates,
}

impl<'a> Pattern<'a> {
    fn pair(
        plan: &'a Plan,
        policy: &'a Policy,
        step: usize,
        item: &str,
        qty: f64,
        left: &str,
        right: &str,
    ) -> Option<Self> {
        let mut out = Unit::new(plan, step, item, qty)?;
        let a = Unit::new(plan, provider(plan, left)?, left, out.feed.remove(left)?)?;
        let z = Unit::new(plan, provider(plan, right)?, right, out.feed.remove(right)?)?;
        if a.side > out.side
            || z.side > out.side
            || a.feed.contains_key(right)
            || z.feed.contains_key(left)
        {
            return None;
        }
        let units = [a, out, z];
        let mut input = Rates::new();
        for u in &units {
            for (k, &q) in &u.feed {
                *input.entry(k.clone()).or_default() += q;
            }
        }
        if !(1..=2).contains(&input.len()) || input.contains_key(item) {
            return None;
        }
        Some(Self {
            plan,
            policy,
            qty,
            units,
            input,
        })
    }

    fn minimum(&self) -> usize {
        let work = self.units.iter().map(|u| {
            u.work * self.policy.margin / self.plan.processes[u.step].capacity(self.policy.towers)
        });
        let incoming = self.input.iter().map(|(k, q)| {
            let lane = self.policy.lane.min(data().belt_rate(k) / 2.);
            q / (lane * if self.input.len() == 1 { 2. } else { 1. })
        });
        (work.chain(incoming).fold(1., f64::max) - EPS).ceil() as usize
    }

    fn place_pickups(
        &self,
        block: &mut Block,
        unit: &Unit,
        x: i32,
        n: usize,
        both: bool,
        streams: &mut [Lane],
    ) -> Option<()> {
        if unit.feed.is_empty() {
            return Some(());
        }
        let b = &mut block.cell.board;
        let mut pads = (x..x + unit.side)
            .filter(|&x| b.get(P(x, -1)).is_none() && b.get(P(x, -2)).is_none())
            .map(|x| P(x, -1))
            .collect::<Vec<_>>();
        pads.sort_by_key(|p| p.0.abs_diff(x + unit.side / 2));
        let mut hands = Vec::new();
        let k = if both { 2. } else { 1. };
        for (name, q) in &unit.feed {
            let rate = q * k / n as f64;
            let group = hands::pickup(
                &[(name.as_str(), rate)],
                pads.len() - hands.len(),
                self.policy,
            )?;
            let per = rate / group.hands.len() as f64;
            for hand in group.hands {
                hands.push((name, per, hand));
            }
        }
        hands.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut slots = Vec::new();
        for (name, q, hand) in hands {
            let idx = streams
                .iter()
                .enumerate()
                .filter(|(_, l)| l.can_add(name, q, self.policy))
                .min_by(|(_, a), (_, b)| a.fill(name).total_cmp(&b.fill(name)))?
                .0;
            *streams[idx].loads.entry(name.to_owned()).or_default() += q;
            slots.push((idx, name, hand))
        }
        slots.sort_by_key(|(idx, _, _)| *idx);
        pads.truncate(slots.len());
        if both {
            pads.sort_by_key(|p| p.0)
        }
        for ((idx, name, mut hand), p) in slots.into_iter().zip(pads) {
            if self.input.len() > 1 {
                hand.filter = Some(name.to_owned())
            }
            hands::place(
                b,
                &[p],
                S,
                &hands::Pickup {
                    hands: vec![hand],
                    peak: 0.,
                },
                &[name],
            )?;
            streams[idx].contacts.insert(p.0);
        }
        Some(())
    }

    fn materialize(&self, n: usize, share: bool, faces: [&Face; 3]) -> Option<Block> {
        let [left, receiver, right] = &self.units;
        let mut c = Block::new("row", receiver.step);
        let width = left.side + receiver.side + right.side + 2;
        let mut centers = Vec::new();
        let mut drops = BTreeSet::new();
        let mut base = 0;
        let oy = receiver.side + 1;
        let mut station = 0;
        while station < n {
            let paired = share && station + 1 < n;
            let copies = if paired { 2 } else { 1 };
            let span = if paired {
                2 * width - right.side
            } else {
                width
            };
            let mut streams = vec![Lane::default(); copies];
            for (i, u) in self.units.iter().enumerate() {
                let x0 = [0, left.side + 1, width - right.side][i];
                let shared = paired && i == 2;
                for j in 0..if shared { 1 } else { copies } {
                    let x = base + if j == 0 { x0 } else { span - x0 - u.side };
                    let p = u.place(
                        &mut c,
                        self.plan,
                        x,
                        if shared { 2. } else { 1. } / n as f64,
                        faces[i],
                    )?;
                    if i == 1 {
                        centers.push(p.0)
                    }
                    self.place_pickups(
                        &mut c,
                        u,
                        x,
                        n,
                        shared,
                        if shared {
                            &mut streams
                        } else {
                            &mut streams[j..=j]
                        },
                    )?;
                }
            }
            for (i, stream) in streams.iter().enumerate() {
                let drive = if i == 0 { E } else { W };
                let mut next = if i == 0 { base } else { base + span - 1 };
                let mixed = stream.loads.len() > 1;
                if mixed {
                    next = P(next, 0).step((drive + 2) % 4, 1).0;
                }
                let stop = *if i == 0 {
                    stream.contacts.last()?
                } else {
                    stream.contacts.first()?
                };
                let p = P(next, -2);
                let loads = stream
                    .loads
                    .iter()
                    .map(|(name, q)| (name.as_str(), *q))
                    .collect::<Vec<_>>();
                for (j, &(name, q)) in loads.iter().enumerate() {
                    let d = if mixed { [S, N][j] } else { drive };
                    c.inlet(
                        name,
                        q,
                        Pin::new(p, d),
                        q > data().belt_rate(name) * 0.5 + EPS,
                    );
                }
                bus(
                    &mut c.cell.board,
                    -2,
                    next,
                    stop,
                    &stream.contacts,
                    &loads,
                    false,
                )?;
                if !paired {
                    c.cell.board.reserved.insert(P(stop + 1, -2));
                }
                let middle = if i == 0 {
                    base + left.side + 1
                } else {
                    base + span - 1 - left.side - receiver.side
                };
                for (u, x, d) in [
                    (
                        left,
                        if i == 0 {
                            middle - 1
                        } else {
                            middle + receiver.side
                        },
                        drive,
                    ),
                    (
                        right,
                        if i == 0 {
                            middle + receiver.side
                        } else {
                            middle - 1
                        },
                        (drive + 2) % 4,
                    ),
                ] {
                    let mut pads = (0..u.side.min(receiver.side))
                        .map(|y| P(x, y))
                        .collect::<Vec<_>>();
                    pads.sort_by_key(|p| p.1.abs_diff(u.side / 2));
                    let need = u.work * self.plan.processes[u.step].outputs[&u.item] / n as f64;
                    hands::transfer(
                        &mut c.cell.board,
                        &pads,
                        d,
                        &u.item,
                        need,
                        self.policy,
                        None,
                    )?;
                }
                let mut pads = (middle..middle + receiver.side)
                    .map(|x| P(x, oy - 1))
                    .collect::<Vec<_>>();
                pads.sort_by_key(|p| p.0.abs_diff(middle + receiver.side / 2));
                let used = hands::transfer(
                    &mut c.cell.board,
                    &pads,
                    S,
                    &receiver.item,
                    self.qty / n as f64,
                    self.policy,
                    Some(self.plan),
                )?;
                drops.extend(pads[..used].iter().map(|p| p.0));
            }
            station += copies;
            if paired {
                base += span + 2 + i32::from(streams[1].loads.len() > 1);
            } else {
                base = (base + span)
                    .max(*streams[0].contacts.last()? + 2 + i32::from(self.input.len() > 1));
            }
        }
        let stop = *drops.last()?;
        // A saturated row needs a straight three-tile tail so discharge::stage
        // can merge the final hand through a separate short queue.
        if n > 1
            && self.policy.allow_spur
            && self.plan.outputs_s.contains_key(&receiver.item)
            && self.qty + EPS >= data().belt_rate(&receiver.item) * 0.5
        {
            drops.extend([stop - 1, stop - 2]);
        }
        bus(
            &mut c.cell.board,
            oy,
            *drops.first()?,
            stop,
            &drops,
            &[(&receiver.item, self.qty)],
            true,
        )?;
        c.outlet(&receiver.item, self.qty, Pin::new(P(stop, oy), E));
        c.details = json!({"item":receiver.item,"recipe":self.plan.processes[receiver.step].recipe,"rate":self.qty,"centers":centers,"count":n,"chain":[left.item,right.item],"share":share});
        c.finish().ok()
    }
}

#[derive(Clone, Default)]
struct Lane {
    contacts: BTreeSet<i32>,
    loads: Rates,
}
impl Lane {
    fn fill(&self, k: &str) -> f64 {
        self.loads.get(k).copied().unwrap_or_default()
    }
    fn can_add(&self, k: &str, q: f64, policy: &Policy) -> bool {
        let mixed = self.loads.keys().any(|v| v != k);
        let limit = |name: &str| {
            policy.lane.min(data().belt_rate(name) * 0.5) * if mixed { 1. } else { 2. }
        };
        self.fill(k) + q <= limit(k) + EPS && self.loads.iter().all(|(k, q)| *q <= limit(k) + EPS)
    }
}

// Expose every pickup or discharge tile and leave the intervening span
// available for fluid crossings and shared beacons. The normalization pass
// converts unused spans to surface belts after routing.
fn bus(
    b: &mut Board,
    y: i32,
    start: i32,
    stop: i32,
    contacts: &BTreeSet<i32>,
    names: &[(&str, f64)],
    output: bool,
) -> Option<()> {
    let d = if start <= stop { E } else { W };
    let step = if d == E { 1 } else { -1 };
    let pos = |x: i32| P(start + x * step, y);
    let contacts = contacts
        .iter()
        .map(|&x| (x - start) * step)
        .collect::<BTreeSet<_>>();
    let (start, stop) = (0, (stop - start) * step);
    let reach = data().belts["turbo"].reach;
    let mut next = vec![None; (stop - start + 2) as usize];
    next[(stop + 1 - start) as usize] = Some((0, 0));
    for x in (start..=stop).rev() {
        if b.get(pos(x)).is_some() {
            continue;
        }
        let mut choice = next[(x + 1 - start) as usize].map(|(n, _)| (n + 1, x));
        if x != start && !(output && contacts.contains(&x)) {
            let until = contacts
                .range((x + 1)..)
                .next()
                .copied()
                .unwrap_or(stop)
                .min(x + reach);
            for z in (x + 2..=until).rev() {
                if (output && contacts.contains(&z)) || b.get(pos(z)).is_some() {
                    continue;
                }
                if let Some((n, _)) = next[(z + 1 - start) as usize] {
                    if choice.is_none_or(|(cost, _)| cost > n + 2) {
                        choice = Some((n + 2, z))
                    }
                }
            }
        }
        next[(x - start) as usize] = choice;
    }
    let mut x = start;
    while x <= stop {
        let (_, z) = next[(x - start) as usize]?;
        let a = pos(x);
        let end = pos(z);
        if z == x {
            b.belt(a, d).ok()?;
        } else {
            b.underground(a, end, d, 1).ok()?;
        }
        for &(k, _) in names {
            b.tag(a, k);
            b.tag(end, k);
        }
        x = z + 1;
    }
    Some(())
}

fn coverage(b: &Block, plan: &Plan) -> Option<usize> {
    let c = &b.cell;
    let margin = P(4, 3);
    let size = c.size + margin + margin;
    let offset = margin - c.origin;
    let mut board = Board::default();
    board.append(&c.board, offset).ok()?;
    for f in &c.inputs {
        board.reserved.insert(f.pin.before() + offset);
    }
    for f in &c.outputs {
        board.reserved.insert(f.pin.next() + offset);
    }
    crate::towers::assign(
        &mut board,
        size,
        &[],
        plan,
        std::slice::from_ref(c),
        &[offset],
        0,
    )
    .ok()?;
    Some(board.entities.len() - c.board.entities.len())
}

pub(super) fn select(
    plan: &Plan,
    policy: &Policy,
    step: usize,
    item: &str,
    rate: f64,
) -> Option<Block> {
    // Interleave uncombined rows, dedicated sources and shared sources.
    // A trial can still use dedicated sources when a paired face is too slow.
    if !policy.direct
        || !policy.shared
        || !policy.side_ports
        || policy.variant.is_multiple_of(2)
        || rate > data().belt_rate(item) * 0.5 + EPS
    {
        return None;
    }
    let slots = plan.processes[step]
        .inputs
        .keys()
        .filter(|k| !data().is_fluid(k) && provider(plan, k).is_some())
        .collect::<Vec<_>>();
    let mut best = None;
    let sharing = policy.grouped && (policy.variant / 2) % 2 == 1;
    for left in &slots {
        for right in &slots {
            if left == right {
                continue;
            }
            let Some(p) = Pattern::pair(plan, policy, step, item, rate, left, right) else {
                continue;
            };
            let [a, receiver, z] = &p.units;
            let Some(front) = a.faces(plan, false) else {
                continue;
            };
            let Some(middle) = receiver.faces(plan, true) else {
                continue;
            };
            let Some(back) = z.faces(plan, false) else {
                continue;
            };
            let low = p.minimum();
            // The shared block cannot outgrow a routing region. Avoid turning
            // one slow ingredient into a long row of idle receiving machines.
            let receiver_count = (receiver.work * policy.margin
                / plan.processes[step].capacity(policy.towers)
                - EPS)
                .ceil()
                .max(1.) as usize;
            let slot_area = (receiver.side + 4) * (a.side + receiver.side + 2);
            let limit = (crate::fabric::GRID_TILES / slot_area as i64) as usize;
            if low > limit || low > receiver_count.saturating_add(1) {
                continue;
            }
            for n in low..=low.saturating_add(1).min(limit) {
                for share in [true, false] {
                    if share
                        && (!sharing
                            || n < 2
                            || 2. * z.work * policy.margin / n as f64
                                > plan.processes[z.step].capacity(policy.towers) + EPS)
                    {
                        continue;
                    }
                    for x in &front {
                        for y in &middle {
                            for t in &back {
                                let Some(b) = p.materialize(n, share, [x, y, t]) else {
                                    continue;
                                };
                                let c = &b.cell;
                                let arms = c
                                    .board
                                    .entities
                                    .iter()
                                    .filter(|e| e.name.ends_with("inserter"))
                                    .count();
                                let area = c.size.area() as usize;
                                let input = c.inputs.len();
                                let Some(towers) = coverage(&b, plan) else {
                                    continue;
                                };
                                let score = match policy.objective.as_str() {
                                    "arms" => (arms, input, area),
                                    "inputs" => (input, area, arms),
                                    "cost" => (c.count, towers, arms),
                                    _ => (area, arms, input),
                                };
                                let key =
                                    (score, towers, c.board.entities.len(), c.board.tunnels.len());
                                if best.as_ref().is_none_or(|(k, _)| key < *k) {
                                    best = Some((key, b))
                                }
                            }
                        }
                    }
                }
                if best.is_some() {
                    break;
                }
            }
        }
    }
    best.map(|(_, b)| b)
}

#[cfg(test)]
mod tests;
