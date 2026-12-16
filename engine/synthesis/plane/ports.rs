//! Assign exposed perimeter intervals to the material still carried by
//! belts. A belt and its inserters are placed together with their approach.
use super::*;
use crate::{geometry::fluid_sockets, inserters};

pub(super) fn fluids(
    board: &mut Board,
    plan: &Plan,
    a: &Allocation,
    p: &pose::Pose,
    variant: usize,
) -> Option<()> {
    for (i, u) in a
        .units
        .iter()
        .enumerate()
        .filter(|(_, u)| !u.fluids.is_empty())
    {
        let center = p.centers[i];
        let op = &plan.processes[u.step];
        let openings = |turn| {
            let sockets = fluid_sockets(&op.machine, &op.recipe, turn).ok()?;
            let mut connected = Vec::new();
            let mut alternatives = Vec::new();
            for s in &sockets {
                let tile = center + P(s.dx, s.dy);
                if board.openings.get(&tile).is_some_and(|k| k != &s.fluid) {
                    return None;
                }
                alternatives.push((tile, s.fluid.clone()));
            }
            let mut access = 0;
            for name in u.fluids.keys() {
                let mut best = None;
                for s in sockets.iter().filter(|s| s.inlet && s.fluid == *name) {
                    let tile = center + P(s.dx, s.dy);
                    let free = board.get(tile).is_none();
                    if !free && !board.pipes.get(name).is_some_and(|ps| ps.contains(&tile)) {
                        continue;
                    }
                    if tile.neighbors().iter().any(|q| {
                        board
                            .pipes
                            .iter()
                            .any(|(k, ps)| k != name && ps.contains(q))
                            || connected.iter().any(|(p, _, k)| p == q && k != name)
                    }) {
                        continue;
                    }
                    let choices = tile
                        .neighbors()
                        .iter()
                        .filter(|q| board.get(**q).is_none())
                        .count();
                    let score = (usize::from(!free), choices, usize::from(s.primary));
                    if best.as_ref().is_none_or(|(old, _, _)| score > *old) {
                        best = Some((score, tile, s.direction));
                    }
                }
                let (score, tile, dir) = best?;
                access += score.1 + 4 * score.0;
                connected.push((tile, dir, name.clone()));
            }
            Some((access, turn, alternatives, connected))
        };
        let (_, turn, all, ports) = (0..4)
            .map(|d| (d + variant % 4) as u8 % 4)
            .filter_map(openings)
            .max_by_key(|s| s.0)?;
        let index = board.occ[&center];
        board.entities[index].d = turn;
        board.openings.extend(all);
        for (p, dir, k) in ports {
            board.pipe(p, &k).ok()?;
            board.faces.push((p, dir, k));
        }
    }
    Some(())
}

#[derive(Clone, Copy)]
pub(super) struct Window {
    pub head: Pin,
    pub tail: Pin,
    pub face: u8,
}

impl Window {
    fn belt(self) -> impl Iterator<Item = P> {
        (0..=self.head.p.distance(self.tail.p)).map(move |i| self.head.p.step(self.head.d, i))
    }
    fn pads(self) -> impl Iterator<Item = P> {
        self.belt().map(move |p| p.step(self.face, -1))
    }
}

pub(super) struct Run<'a> {
    pub item: &'a str,
    pub rate: f64,
    pub window: Window,
    pub output: bool,
    pub paired: Option<(&'a str, f64)>,
}

struct Request<'a> {
    owner: usize,
    paired: Option<(&'a str, f64)>,
    item: &'a str,
    rate: f64,
    pickup: Option<hands::Pickup>,
    lane: Option<u8>,
    count: usize,
}

fn requests<'a>(plan: &Plan, a: &'a Allocation, policy: &Policy) -> Option<Vec<Request<'a>>> {
    let mut todo = Vec::new();
    let total = a.units[..a.outputs].iter().map(|u| u.rate).sum::<f64>();
    let half = data().belt_rate(&a.units[0].item) * 0.5;
    let mut remaining = total * 0.5;
    let split = total / a.outputs as f64 * a.outputs.div_ceil(2) as f64 > half + EPS;
    for (owner, u) in a.units.iter().enumerate() {
        let side = data().machines[&plan.processes[u.step].machine].size as usize;
        for (item, &qty) in &u.feed {
            let n = ((qty / data().belt_rate(item) - EPS).ceil() as usize).max(1);
            let (parts, pickup) = (n..=4 * side).find_map(|n| {
                let pickup = hands::pickup(&[(item, qty / n as f64)], side, policy)?;
                Some((n, pickup))
            })?;
            for _ in 0..parts {
                todo.push(Request {
                    owner,
                    item,
                    paired: None,
                    rate: qty / parts as f64,
                    count: pickup.hands.len(),
                    pickup: Some(pickup.clone()),
                    lane: None,
                });
            }
        }
        if owner >= a.outputs {
            continue;
        }
        let arm = inserters::output(&u.item);
        let grip = match arm {
            STACK => 16,
            BULK => 12,
            _ => 3,
        };
        let speed = inserters::speed(arm, "extract")
            * policy.hand_use
            * data().stack(&u.item).min(grip) as f64
            / grip as f64;
        let mut add = |rate: f64, lane| {
            if rate > EPS {
                let count = ((rate / speed - EPS).ceil() as usize).max(1);
                if count > side {
                    return None;
                }
                todo.push(Request {
                    owner,
                    paired: None,
                    item: &u.item,
                    rate,
                    pickup: None,
                    lane,
                    count,
                });
            }
            Some(())
        };
        if split {
            let first = remaining.min(u.rate);
            remaining -= first;
            add(first, Some(1))?;
            add(u.rate - first, Some(3))?;
        } else {
            add(u.rate, None)?;
        }
    }
    Some(todo)
}

// Two low-rate ingredients may share one approach. The side-loading
// directions are opposite so each ingredient has its own lane.
fn combine(todo: &mut Vec<Request>, a: &Allocation, plan: &Plan, policy: &Policy) -> bool {
    let mut combined = false;
    for i in (0..todo.len()).rev() {
        let Some(r) = todo.get(i) else {
            continue;
        };
        if r.pickup.is_none() || r.paired.is_some() || r.rate > data().belt_rate(r.item) * 0.5 + EPS
        {
            continue;
        }
        let side = data().machines[&plan.processes[a.units[r.owner].step].machine].size;
        let Some((j, group)) = (0..i).find_map(|j| {
            let other = &todo[j];
            if other.owner != r.owner
                || other.pickup.is_none()
                || other.paired.is_some()
                || other.item == r.item
                || other.rate > data().belt_rate(other.item) * 0.5 + EPS
            {
                return None;
            }
            let arms = hands::pickup(
                &[(other.item, other.rate), (r.item, r.rate)],
                side as usize,
                policy,
            )?;
            Some((j, arms))
        }) else {
            continue;
        };
        let item = (r.item, r.rate);
        todo[j].paired = Some(item);
        todo[j].count = group.hands.len();
        todo[j].pickup = Some(group);
        todo.remove(i);
        combined = true;
    }
    combined
}

struct Choice {
    window: Window,
    footprint: Vec<P>,
    score: i32,
}

fn choices(
    board: &Board,
    center: P,
    r: &Request,
    through: bool,
    variant: usize,
) -> Option<Vec<Choice>> {
    let mut options = Vec::new();
    let side = board.get(center)?.size.0;
    let origin = center - P(side / 2, side / 2);
    for face in 0..4 {
        let step = (face + 1) % 4;
        let corner = match face {
            N => origin,
            E => origin + P(side - 1, 0),
            S => origin + P(side - 1, side - 1),
            _ => origin + P(0, side - 1),
        };
        for offset in 0..=side - r.count as i32 {
            let a = corner.step(face, 2).step(step, offset);
            let z = a.step(step, r.count as i32 - 1);
            for (first, last, d) in [(a, z, step), (z, a, (step + 2) % 4)] {
                if r.lane.is_some_and(|lane| (face + 4 - d) % 4 != lane) {
                    continue;
                }
                let head = Pin::new(first, d);
                let tail = Pin::new(last, d);
                let window = Window { head, tail, face };
                let outlet = r.pickup.is_none();
                let mut footprint = window.pads().chain(window.belt()).collect::<Vec<_>>();
                if !outlet || through {
                    footprint.push(head.before());
                }
                if outlet {
                    footprint.push(tail.next());
                }
                if r.paired.is_some() {
                    footprint.push(head.before().step(d + 1, 1));
                    footprint.push(head.before().step(d + 3, 1));
                }
                if footprint.iter().any(|&p| board.get(p).is_some()) {
                    continue;
                }
                let mouth = if outlet { tail.next() } else { head.before() };
                let open = mouth
                    .neighbors()
                    .iter()
                    .filter(|&&p| board.get(p).is_none())
                    .count();
                let flow = if outlet || variant.is_multiple_of(2) {
                    E
                } else {
                    W
                };
                let preference = if d == flow {
                    0
                } else if d % 2 == flow % 2 {
                    3
                } else {
                    1
                };
                let align = (2 * offset + r.count as i32 - side).abs();
                let score = (4 - open as i32) * 4 + preference * if outlet { 4 } else { 2 } + align;
                options.push(Choice {
                    window,
                    footprint,
                    score,
                });
            }
        }
    }
    options.sort_by_key(|o| o.score);
    (!options.is_empty()).then_some(options)
}

fn allocate(
    options: &[Vec<Choice>],
    order: &mut [usize],
    busy: &mut BTreeSet<P>,
    selected: &mut [usize],
    budget: &mut usize,
) -> bool {
    if order.is_empty() {
        return true;
    }
    let open = |c: &Choice| !c.footprint.iter().any(|p| busy.contains(p));
    let mut best = (usize::MAX, 0);
    for (j, &i) in order.iter().enumerate() {
        let n = options[i].iter().filter(|c| open(c)).take(best.0).count();
        if n == 0 {
            return false;
        }
        if n < best.0 {
            best = (n, j);
        }
    }
    order.swap(0, best.1);
    let i = order[0];
    for (j, c) in options[i].iter().enumerate() {
        if *budget == 0 {
            return false;
        }
        if c.footprint.iter().any(|p| busy.contains(p)) {
            continue;
        }
        *budget -= 1;
        selected[i] = j;
        busy.extend(&c.footprint);
        if allocate(options, &mut order[1..], busy, selected, budget) {
            return true;
        }
        for p in &c.footprint {
            busy.remove(p);
        }
    }
    false
}

fn assign(board: &Board, p: &pose::Pose, todo: &[Request], variant: usize) -> Option<Vec<Window>> {
    let through = todo.iter().filter(|r| r.pickup.is_none()).count() > 1;
    let options = todo
        .iter()
        .map(|r| choices(board, p.centers[r.owner], r, through, variant))
        .collect::<Option<Vec<_>>>()?;
    let mut order = (0..todo.len()).collect::<Vec<_>>();
    order.sort_by_key(|&i| (options[i].len(), Reverse(todo[i].count)));
    let mut selected = vec![0; todo.len()];
    let mut budget = todo.len() * 8 + 24;
    if !allocate(
        &options,
        &mut order,
        &mut BTreeSet::new(),
        &mut selected,
        &mut budget,
    ) {
        return None;
    }
    Some(
        selected
            .into_iter()
            .enumerate()
            .map(|(i, j)| options[i][j].window)
            .collect(),
    )
}

// A window on a through belt has two reserved ends. Reversing that belt
// exchanges its end roles and lane identity without moving either arm or belt.
fn distribute(todo: &[Request], windows: &mut [Window], variant: usize) {
    let mut lanes = [Vec::new(), Vec::new()];
    let mut total = 0.;
    for (i, r) in todo.iter().enumerate() {
        if r.pickup.is_some() {
            continue;
        }
        if r.lane.is_some() {
            return;
        }
        let w = windows[i];
        total += r.rate;
        lanes[usize::from((w.face + 4 - w.head.d) % 4 == 1)].push(i);
    }
    let n = lanes[0].len() + lanes[1].len();
    if n < 2 {
        return;
    }
    let heavy = usize::from(lanes[1].len() > lanes[0].len());
    let ids = &lanes[heavy];
    let half = data().belt_rate(todo[ids[0]].item) * 0.5;
    if total + EPS < half {
        return;
    }
    let max = (((half + EPS) / (total / n as f64)).floor() as usize).min(n - 1);
    for i in 0..ids.len().saturating_sub(max) {
        let j = ids[(i + variant % ids.len()) % ids.len()];
        let w = &mut windows[j];
        let d = (w.head.d + 2) % 4;
        (w.head, w.tail) = (Pin::new(w.tail.p, d), Pin::new(w.head.p, d));
    }
}

pub(super) fn place<'a>(
    block: &mut Block,
    plan: &Plan,
    policy: &Policy,
    a: &'a Allocation,
    p: &pose::Pose,
    variant: usize,
) -> Option<Vec<Run<'a>>> {
    let mut todo = requests(plan, a, policy)?;
    let board = &mut block.cell.board;
    let mut windows = assign(board, p, &todo, variant).or_else(|| {
        if !combine(&mut todo, a, plan, policy) {
            return None;
        }
        assign(board, p, &todo, variant)
    })?;
    distribute(&todo, &mut windows, variant);
    let mut runs = Vec::with_capacity(todo.len());
    for (r, window) in todo.into_iter().zip(windows) {
        let pads = window.pads().collect::<Vec<_>>();
        if let Some(group) = &r.pickup {
            let mut names = vec![r.item];
            if let Some((other, _)) = r.paired {
                names.push(other);
                let tile = window.head.before();
                board.belt(tile, window.head.d).ok()?;
                board.tag(tile, r.item);
                board.tag(tile, other);
            }
            hands::place(board, &pads, (window.face + 2) % 4, group, &names)?;
        } else {
            hands::transfer(
                board,
                &pads,
                window.face,
                r.item,
                r.rate,
                policy,
                Some(plan),
            )?;
        }
        for tile in window.belt() {
            board.belt(tile, window.head.d).ok()?;
            board.tag(tile, r.item);
            if let Some((other, _)) = r.paired {
                board.tag(tile, other);
            }
        }
        runs.push(Run {
            item: r.item,
            rate: r.rate,
            window,
            output: r.pickup.is_none(),
            paired: r.paired,
        });
    }
    Some(runs)
}
