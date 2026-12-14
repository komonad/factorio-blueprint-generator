//! Measure consumption at a finite receiver. Transport-line arrivals remain
//! independent evidence of upstream supply and the instantaneous belt load.
use super::{checks, integer, num, text, Result};
use crate::catalog::data;
use serde_json::{json, Value};
use std::borrow::Cow;

pub(super) fn control<'a>(base: &'a str, period: &Value) -> Cow<'a, str> {
    if period.is_null() {
        return Cow::Borrowed(base);
    }
    let src = super::supply::apply(
        base.to_owned(),
        [
            (
                "local function commission(i,spec)",
                format!(
                    "{}\nlocal function commission(i,spec)",
                    include_str!("lua/demand.lua")
                ),
            ),
            (
                "t.target=spec.sinks[k].rate",
                "t.target=spec.sinks[k].rate\n    attach_demand(c,t)".to_owned(),
            ),
            (
                "total=t.total,rate=t.total",
                "demand=t.demand,total=t.total,rate=t.total".to_owned(),
            ),
            (
                "target=sink.target,samples=sink.series",
                "target=sink.target,samples=sink.series,demand=sink.demand".to_owned(),
            ),
            (
                "if cfg.array then array_tick(event.tick) return end",
                r#"if not cfg.array or event.tick<=cfg.warmup*60+cfg.array.check then
    for _,c in ipairs(contexts) do
      for _,t in ipairs(c.sinks) do sample_sink(c,t,event.tick) end
    end
  end
  if cfg.array then
    array_tick(event.tick)
    if event.tick==cfg.warmup*60+cfg.array.check then
      for _,c in ipairs(contexts) do
        for _,t in ipairs(c.sinks) do release_sink(t) end
      end
    end
    return
  end"#
                    .to_owned(),
            ),
        ],
    );
    Cow::Owned(src)
}

pub(super) fn validate_period(period: &Value, seconds: u64) -> Result<()> {
    if period.is_null() {
        return Ok(());
    }
    if period == "auto" {
        if seconds < 2 {
            return Err("自动识别交付周期至少需要两秒观测，或指定 --period 1".into());
        }
    } else if period.as_u64().is_none_or(|p| p == 0 || p > seconds) {
        return Err("交付周期应为 auto 或不超过观测时长的正整数秒数".into());
    }
    Ok(())
}

struct History {
    target: f64,
    fluid: bool,
    taken: Vec<f64>,
    stock_delta: f64,
    stock_low: f64,
    stock_high: f64,
    arrivals: f64,
}

fn tolerance(q: f64) -> f64 {
    1e-6 + q.abs() * 1e-10
}

impl History {
    fn read(o: &Value, seconds: usize) -> Result<Self> {
        let name = text(o.get("name").unwrap_or(&o["item"]))?;
        let target = num(&o["target"])?;
        let fluid = data().is_fluid(name);
        let d = &o["demand"];
        let mut taken = checks::values(&d["series"], fluid)?;
        let stock = checks::values(&d["stock"], fluid)?;
        if taken.len() != seconds || stock.len() != seconds + 1 || seconds == 0 {
            return Err(format!("{name} 的取货记录长度不符"));
        }
        let withdrawn = num(&d["withdrawn"])?;
        let min = num(&d["tick_stock_min"])?;
        let max = num(&d["tick_stock_max"])?;
        let late = integer(&d["late_ticks"])?;
        let first = integer(&d["first_debt"])?;
        let debt = num(&d["max_debt"])?;
        if (taken[seconds - 1] - withdrawn).abs() > tolerance(withdrawn)
            || min < 0.
            || max < min
            || stock.iter().any(|&v| v < min - 1e-6 || v > max + 1e-6)
            || late > seconds as u64 * 60
            || first > seconds as u64 * 60
            || (late == 0) != (first == 0)
            || (late == 0) != (debt <= 1e-6)
            || debt < 0.
        {
            return Err(format!("{name} 的收货库存或欠货记录不一致"));
        }
        // Cargo stack size describes an inventory slot. Inserter capacity
        // only bounds the number transferred in one swing.
        let capacity = data()
            .cargo
            .get(name)
            .map_or_else(|| data().stack(name) as u64, |c| c.stack);
        if !fluid
            && (integer(&d["capacity"])? != capacity
                || max > capacity as f64
                || (integer(&d["slots"])? != 1 && d["bar"] != true))
        {
            return Err(format!("{name} 的收货缓存超过一个物品栏"));
        }
        taken.insert(0, 0.);
        for (i, w) in taken.windows(2).enumerate() {
            let limit = target * (i + 1) as f64;
            let due = if fluid { limit } else { (limit + 1e-8).floor() };
            if w[0] > w[1] + tolerance(due)
                || w[1] > due + tolerance(due)
                || due - w[1] > debt + tolerance(due)
            {
                return Err(format!("{name} 第 {} 秒累计取货量或欠货量不符", i + 1));
            }
        }
        let arrivals = if let Some(samples) = o.get("samples") {
            checks::values(samples, fluid)?.iter().sum()
        } else {
            num(&o["total"])?
        };
        Ok(Self {
            target,
            fluid,
            taken,
            stock_delta: stock[seconds] - stock[0],
            stock_low: min,
            stock_high: max,
            arrivals,
        })
    }

    // Cumulative withdrawals never get ahead of demand. At each period
    // boundary the backlog must therefore be zero, without offsetting
    // missed demand with production from another outlet or another period.
    fn meets(&self, p: usize) -> bool {
        let q = self.target * p as f64;
        if !self.fluid && (q - q.round()).abs() > tolerance(q) {
            return false;
        }
        self.taken
            .iter()
            .step_by(p)
            .enumerate()
            .all(|(k, &v)| (v - k as f64 * q).abs() <= tolerance(v))
    }
    fn describe(&self, p: Option<usize>) -> Value {
        let n = self.taken.len() - 1;
        let total = self.taken[n];
        let min = p.map(|p| {
            (p..=n)
                .step_by(p)
                .map(|t| (self.taken[t] - self.taken[t - p]) / p as f64)
                .fold(f64::INFINITY, f64::min)
        });
        json!({"withdrawn":total,"mean_s":total/n as f64,"minimum_cycle_s":min,
            "arrival_rate_s":self.arrivals/n as f64,"stock_change":self.stock_delta,
            "stock_min":self.stock_low,"stock_max":self.stock_high,
            "end_debt":(self.target*n as f64-total).max(0.),
            "passed":p.is_some_and(|p|self.meets(p))})
    }
}

/// Try every repeated whole-second period. An explicit period may also be
/// used for a single cycle. An unfinished tail stays visible in the report.
pub(super) fn evaluate(
    outputs: &[Value],
    period: &Value,
    seconds: u64,
) -> Result<(Value, Vec<Value>)> {
    validate_period(period, seconds)?;
    if outputs.is_empty() {
        return Err("缺少交付出口".into());
    }
    let n = seconds as usize;
    let logs = outputs
        .iter()
        .map(|v| History::read(v, n))
        .collect::<Result<Vec<_>>>()?;
    let fixed = period.as_u64().map(|p| p as usize);
    let common = |p: usize| logs.iter().all(|h| h.meets(p));
    let witness = fixed.or_else(|| (1..=n / 2).find(|&p| common(p)));
    let passed = witness.is_some_and(common);
    let details = logs
        .iter()
        .map(|h| h.describe(witness.or_else(|| (1..=n / 2).find(|&p| h.meets(p)))))
        .collect();
    Ok((
        json!({"passed":passed,"period_s":witness,"cycles":witness.map_or(0,|p|n/p),
        "tail_s":witness.map_or(n,|p|n%p),"requested":period,"ports":logs.len()}),
        details,
    ))
}
