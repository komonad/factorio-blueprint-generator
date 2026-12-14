use super::*;

/// Coordinates are relative to the fuel conveyor. Opposing output arms put
/// the two banks of machines on different lanes of the delivery belt.
pub(super) struct Frame {
    pub mid: i32,
    pub offset: i32,
    pub separator: i32,
    pub first: i32,
    pub last: i32,
    pub furnaces: i32,
    pub supply: i32,
    pub count: i32,
    pub buffered: bool,
}

impl Frame {
    pub fn new(c: &Cycle<'_>, trial: usize, job: &Job) -> Answer<Self> {
        let p = c.product;
        let ratio = p.runs_s / 2.;
        let product = solid(p)?;
        for (k, v) in p.inputs.iter().chain(p.outputs.iter()) {
            if !data().is_fluid(k) && v * ratio > data().belt_rate(k) / 2. + EPS {
                return Err(format!("{k} 超出单车道能力"));
            }
        }
        if ratio * p.outputs[product] < EPS {
            return Err("出口负载为空".into());
        }
        let margin = [1.03, 1.08, 1.1, 1.15][(trial / 6) % 4];
        let count = (ratio * margin / p.capacity(6)).ceil().max(2.) as i32;
        let count = count + (count % 2);
        if c.cooling.runs_s > 4. * c.cooling.capacity(4) + EPS {
            return Err("双端换热能力不足".into());
        }
        let reserve = [1.05, 1.14, 1.2][(trial / 9) % 3];
        let furnaces =
            ((c.smelt.runs_s / 2. * reserve / c.smelt.capacity(2) - EPS).ceil() as i32).max(2);
        let side = data().machines[&c.split.machine].size;
        // Lateral and transverse clearances compete for the same fluid socket.
        let offset = 3 * side + (trial / 3 % 3) as i32;
        let separator = start::WIDTH + 4 * side + i32::from(offset < 3 * side + 2);
        let supply = separator + 3 * side + 3 + (trial / 9 % 3) as i32;
        let buffered = job.discharge != "straight"
            && p.outputs[product] * p.runs_s + EPS >= data().belt_rate(product);
        let first = supply + 4 * furnaces + 1;
        let last = first + (count + 1) * 6;

        Ok(Self {
            mid: offset + 10,
            offset,
            separator,
            first,
            last,
            furnaces,
            supply,
            count,
            buffered,
        })
    }
    pub fn at(&self, x: i32, s: i32, y: i32) -> P {
        P(x, self.mid + s * y)
    }
    pub fn size(&self) -> P {
        P(self.last + 8, 2 * self.mid + 1)
    }
}

fn header(b: &mut Board, xs: &[i32], y: i32, s: i32, item: &str) -> Answer<()> {
    let d = forward(s);
    for &x in xs {
        b.pipe(P(x, y + 2 * s), item)?;
        tube(b, P(x, y + 3 * s), P(x, y + 8 * s), d, item)?;
        b.pipe(P(x, y + 9 * s), item)?;
    }
    for pair in xs.windows(2) {
        let (x, z) = (pair[0], pair[1]);
        let row = y + 9 * s;
        // The open interval carries heat into the gaps between two beacons.
        tube(b, P(x + 1, row), P(z - 1, row), E, item)?;
    }
    Ok(())
}

fn bank(b: &mut Board, c: &Cycle<'_>, f: &Frame, s: i32) -> Answer<()> {
    let y = f.mid + s * f.offset;
    let machine_dir = |j: i32| if j % 2 == 0 { W } else { E };
    let mut supply = vec![];
    let mut returns = vec![];
    for j in 0..f.count + 2 {
        let x = f.first + 6 * j;
        let end = j == 0 || j == f.count + 1;
        let op = if end { c.cooling } else { c.product };
        let d = if end {
            (machine_dir(j) + 2) % 4
        } else {
            machine_dir(j)
        };
        b.machine(op, P(x, y), d)?;
        for sign in [-1, 1] {
            b.beacon(P(x, y + 6 * sign))?;
        }
        if !end {
            let item = solid(op)?;
            let a = solid(c.split)?;
            let raw = solid(c.smelt)?;
            let outside = forward(s);
            let inside = forward(-s);
            let arm = if f.buffered && j == f.count { x + 2 } else { x };
            hand(b, P(arm, y + 3 * s), inside, item, true, false)?;
            hand(b, P(x, y - 3 * s), inside, a, false, true)?;
            hand(b, P(x + 1, y - 3 * s), inside, raw, false, true)?;
            for sign in [-1, 1] {
                let line = y + 4 * sign;
                if f.buffered && j == f.count && sign == s {
                    // Feed only the last producer through the gap between beacons.
                    // The main lane retains priority over the short side buffer.
                    b.underground(P(x - 5, line), P(x + 3, line), E, 1)?;
                    b.belt(P(x + 2, line), outside)?;
                    for dx in 2..4 {
                        b.belt(P(x + dx, line + s), E)?;
                    }
                    b.belt(P(x + 4, line + s), inside)?;
                    continue;
                }
                if j > 1 {
                    b.underground(P(x - 5, line), P(x, line), E, 1)?;
                } else {
                    b.belt(P(x, line), E)?;
                }
                if j == f.count {
                    b.belt(P(x + 1, line), E)?;
                }
            }
        }
        let left = x - 3;
        if j % 2 == 0 {
            returns.push(left)
        } else {
            supply.push(left)
        }
    }
    returns.push(f.last + 3);
    header(b, &returns, y, -s, c.back)?;
    header(b, &supply, y, s, c.flow)?;
    Ok(())
}

fn delivery(b: &mut Board, f: &Frame, item: &str) -> Answer<()> {
    let merge = f.last + 5;
    for s in [-1, 1] {
        let y = f.mid + s * (f.offset + 4);
        let start = if f.buffered { f.last - 2 } else { f.last - 4 };
        for x in start..merge {
            b.belt(P(x, y), E)?;
        }
        let d = forward(-s);
        for t in 1..=f.offset + 4 {
            b.belt(f.at(merge, s, t), d)?;
        }
    }
    for x in merge..f.size().0 - 1 {
        b.belt(P(x, f.mid), E)?;
    }
    b.port(P(f.size().0 - 1, f.mid), item, true)?;
    Ok(())
}

pub(super) fn place(b: &mut Board, c: &Cycle<'_>, f: &Frame, _trial: usize) -> Answer<()> {
    for s in [-1, 1] {
        bank(b, c, f, s)?;
    }
    delivery(b, f, solid(c.product)?)
}
