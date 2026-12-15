//! Belt-fed recycling cells. A closed pair ejects directly into the opposite
//! recycler. A single pass returns the product to an explicit output belt.

#[cfg(test)]
use crate::board::Flow;
use crate::board::{dimensions, modules, Board, Pin, BULK, P};
use crate::catalog::data;
use crate::plan::{Answer, Job, EPS};
use serde_json::{json, Value};

const RECYCLER: &str = "recycler";
const SPLITTER: &str = "turbo-splitter";

struct Conversion {
    product: &'static str,
    yield_each: f64,
    seconds: f64,
    speed: Option<usize>,
}

impl Conversion {
    fn read(item: &str, job: &Job) -> Answer<Self> {
        let db = data();
        let name = format!("{item}-recycling");
        let recipe = db
            .recipes
            .get(&name)
            .ok_or_else(|| format!("没有可用的回收配方 · {item}"))?;
        let ([(feed, amount)], [(product, quantity)]) = (&recipe.inputs[..], &recipe.outputs[..])
        else {
            return Err("回收单元要求单一原料和单一固体返回物".into());
        };
        if feed != item
            || *amount != 1.
            || db.is_fluid(item)
            || db.is_fluid(product)
            || recipe.shared_probability.is_some()
            || db.spoil_ticks.contains_key(item)
        {
            return Err("回收配方的进出料形式不适用".into());
        }
        let chance = recipe
            .independent_probability
            .as_ref()
            .and_then(|p| p.get(product))
            .copied()
            .unwrap_or(1.);
        let extra = recipe
            .extra_count_fraction
            .as_ref()
            .and_then(|p| p.get(product))
            .and_then(Value::as_f64)
            .unwrap_or(0.);
        let yield_each = (quantity + extra) * chance;
        if !(yield_each > 0. && recipe.time > 0.) {
            return Err("缺少有效的回收产出或耗时".into());
        }
        Ok(Self {
            product,
            yield_each,
            seconds: recipe.time,
            speed: job.speed_override(&name),
        })
    }

    fn slots(&self, crafts_s: f64) -> Answer<usize> {
        let db = data();
        let machine = &db.machines[RECYCLER];
        let quality = crate::quality::active();
        let base = quality.machines.multiplier(db) * machine.speed / self.seconds;
        let bonus = crate::quality::active_modules().speed_bonus(db);
        (0..=machine.slots)
            .filter(|&n| self.speed.is_none_or(|s| n == s))
            .find(|&n| base * (1. + n as f64 * bonus) + EPS >= crafts_s)
            .ok_or_else(|| format!("回收机需求超出机内插件容量 · {crafts_s:.2} 次/秒"))
    }

    fn loop_slots(&self, rate: f64) -> Answer<(usize, usize)> {
        let p = self.yield_each;
        if p >= 1. {
            return Err("回收环路无法净消纳物品".into());
        }
        // Only the first recycler receives fresh feed. Its load also includes
        // material that survives both loss events and enters the loop again.
        let first = rate / (1. - p * p);
        let second = first * p;
        let size =
            |mean: f64, variance: f64| self.slots((mean * 1.15).max(mean + 2. * variance.sqrt()));
        Ok((
            size(first, first * p * p)?,
            size(second, first * p * (1. - p))?,
        ))
    }
}

#[derive(Clone, Copy)]
struct Frame {
    start: P,
    d: u8,
    across: u8,
}

impl Frame {
    fn new(start: P, d: u8, side: i32) -> Answer<Self> {
        if d > 3 || !matches!(side, -1 | 1) {
            return Err("回收单元方向或侧向无效".into());
        }
        Ok(Self {
            start,
            d,
            across: (d as i32 + side).rem_euclid(4) as u8,
        })
    }
    fn at(self, x: i32, y: i32) -> P {
        self.start.step(self.d, x).step(self.across, y)
    }
    fn right(self) -> bool {
        self.across == (self.d + 1) % 4
    }
    fn machine(self, b: &mut Board, offset: i32, slots: usize) -> Answer<()> {
        let a = self.at(offset, 2);
        let z = self.at(offset + 3, 3);
        let d = if offset == 0 {
            self.d
        } else {
            (self.d + 2) % 4
        };
        let P(w, h) = dimensions(RECYCLER, d);
        let center = P(a.0.min(z.0) + w / 2, a.1.min(z.1) + h / 2);
        // The furnace selects its hidden recipe from the inserted item.
        let attrs = if slots == 0 {
            json!({})
        } else {
            json!({"items":modules(0,slots,4)})
        };
        b.add(RECYCLER, center, d, attrs)?;
        Ok(())
    }
    fn inlet(self, b: &mut Board, item: &str, rate: f64) -> Answer<()> {
        if !(rate > 0. && rate.is_finite()) {
            return Err("回收流量必须是有限正数".into());
        }
        let hand_rate = data().stack(item).min(12) as f64 * 6.;
        let hands = (rate / hand_rate).ceil() as i32;
        if hands > 2 || rate > data().belt_rate(item) / 2. + EPS {
            return Err("回收支路需要拆分为多条带".into());
        }
        for x in 0..hands {
            let belt = self.at(x, 0);
            let arm = self.at(x, 1);
            b.belt(belt, self.d)?;
            b.add(BULK, arm, (self.across + 2) % 4, json!({}))?;
            b.tag(belt, item);
            b.tag(arm, item);
        }
        Ok(())
    }
}

fn join(b: &mut Board, unit: &Board) -> Answer<()> {
    if let Some(p) = unit
        .occ
        .keys()
        .find(|p| b.occ.contains_key(p) || b.reserved.contains(p))
    {
        return Err(format!("回收单元与已用地块重叠 · {p:?}"));
    }
    b.append(unit, P(0, 0))
}

/// Feed an opposed recycler pair directly across a producer's edge.
/// Only the first recycler receives fresh items, so its four intake tiles
/// bound the number of parallel hands even on a wider producer.
pub(crate) fn direct(
    b: &mut Board,
    producer: P,
    face: u8,
    along: u8,
    item: &str,
    rate: f64,
    job: &Job,
) -> Answer<()> {
    if face >= 4 || along >= 4 || (along + face).is_multiple_of(2) {
        return Err("直插回收机必须与供料方向垂直".into());
    }
    let conversion = Conversion::read(item, job)?;
    if conversion.product != item {
        return Err("直插回收必须闭合在同一物料上".into());
    }
    let arm_capacity =
        crate::inserters::throughput(BULK, "direct") * data().stack(item).min(12) as f64 / 12.;
    if !rate.is_finite() || rate <= 0. || arm_capacity <= 0. {
        return Err("直插回收流量或机械臂运力无效".into());
    }
    let arms = (rate / arm_capacity).ceil() as i32;
    let donor = b
        .get(producer)
        .filter(|e| e.pos == producer)
        .ok_or("缺少直插回收的生产设备")?;
    let width = if along.is_multiple_of(2) {
        donor.size.1
    } else {
        donor.size.0
    };
    if arms > 4.min(width) {
        return Err("直插回收机缺少送料臂位置".into());
    }
    let (first, second) = conversion.loop_slots(rate)?;
    let edge = donor
        .tiles()
        .filter(|p| {
            b.get(p.step(face, 1))
                .is_none_or(|other| other.pos != producer)
        })
        .min_by_key(|p| p.distance(producer))
        .ok_or("缺少回收机直插边")?;
    let side = if (along + 1) % 4 == face { 1 } else { -1 };
    let frame = Frame::new(edge.step(along, -1), along, side)?;
    let mut local = Board::default();
    for j in 0..arms {
        let arm = frame.at((4 - arms) / 2 + j, 1);
        if b.get(arm.step(face, -1)).is_none_or(|e| e.pos != producer) {
            return Err("直插臂偏离生产设备".into());
        }
        local.add(BULK, arm, (face + 2) % 4, json!({}))?;
        local.tag(arm, item);
    }
    frame.machine(&mut local, 0, first)?;
    frame.machine(&mut local, 4, second)?;
    join(b, &local)
}

/// Start at the first free belt tile. Offset +1 extends to the right of
/// travel, -1 to the left. The opposing pair spans eight by four tiles.
pub(crate) fn absorb(
    b: &mut Board,
    start: P,
    d: u8,
    side: i32,
    item: &str,
    rate: f64,
    job: &Job,
) -> Answer<()> {
    let frame = Frame::new(start, d, side)?;
    let c = Conversion::read(item, job)?;
    if c.product != item {
        return Err(format!("回收 {item} 会返回 {}，需要独立出口", c.product));
    }
    let mut local = Board::default();
    frame.inlet(&mut local, item, rate)?;
    let (first, second) = c.loop_slots(rate)?;
    frame.machine(&mut local, 0, first)?;
    frame.machine(&mut local, 4, second)?;
    join(b, &local)
}

/// Put the original route on the priority output. The returned pin is the
/// splitter tile on this route, so its next tile is available to the caller.
pub(crate) fn install(
    b: &mut Board,
    start: P,
    d: u8,
    side: i32,
    item: &str,
    rate: f64,
    job: &Job,
) -> Answer<Pin> {
    let frame = Frame::new(start, d, side)?;
    let mut local = Board::default();
    let branch = frame.at(0, 1);
    let anchor = P(start.0.max(branch.0), start.1.max(branch.1));
    let priority = if frame.right() { "left" } else { "right" };
    local.add(SPLITTER, anchor, d, json!({"output_priority":priority}))?;
    local.tag(anchor, item);
    absorb(&mut local, frame.at(1, 1), d, side, item, rate, job)?;
    join(b, &local)?;
    Ok(Pin::new(start, d))
}

/// Perform a single conversion. The return rate is the expectation after
/// fractional item counts. The caller routes the belt from the returned pin.
#[cfg(test)]
pub(crate) fn recover(
    b: &mut Board,
    start: P,
    d: u8,
    side: i32,
    item: &str,
    rate: f64,
) -> Answer<Flow> {
    let frame = Frame::new(start, d, side)?;
    let c = Conversion::read(item, &Job::parse("{}")?)?;
    if c.product == item {
        return Err("返回同一物品时需要闭合回收环路".into());
    }
    let mut local = Board::default();
    frame.inlet(&mut local, item, rate)?;
    let flow = rate * c.yield_each;
    if flow > data().belt_rate(c.product) / 2. + EPS {
        return Err("回收产量超出单车道容量".into());
    }
    frame.machine(&mut local, 0, c.slots(rate)?)?;
    // The recycler ejects just left of its center line, including after rotation.
    let p = frame.at(4, if frame.right() { 2 } else { 3 });
    local.belt(p, d)?;
    local.tag(p, c.product);
    join(b, &local)?;
    Ok(Flow::new(c.product, flow, p, d))
}

/// The game reports completions and active ticks for furnaces at these
/// coordinates. Both machines of a pair have independent heat demand.
pub(crate) fn probes(b: &Board) -> Vec<Value> {
    b.entities.iter().filter(|e|e.name==RECYCLER).map(|machine|{
        let arms = b.entities.iter().filter(|e| e.name.ends_with("inserter")
            && machine.tiles().any(|p| p == e.pos.step(e.d,-1))).map(|e|e.center()).collect::<Vec<_>>();
        let p = machine.pos;
        let target = match machine.d {
            0 => p + P(-1,-3),
            1 => p + P(2,-1),
            2 => p + P(0,2),
            _ => p + P(-3,0),
        };
        json!({"machine":machine.center(),"arms":arms,"drop":[target.0,target.1],"heat_w":data().heat_watts[RECYCLER]})
    }).collect()
}

#[cfg(test)]
mod tests;
