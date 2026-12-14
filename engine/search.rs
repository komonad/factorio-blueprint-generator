//! Incremental search. Trial indices identify complete deterministic layouts.

use crate::catalog::data;
use crate::plan::{Answer, Job, Plan};
use crate::report::Candidate;
use crate::{cell, fabric, floor, heat, plan, power, report};
use serde_json::{json, Value};

fn attempt(job: &Job, plan: &Plan, trial: usize) -> Answer<Candidate> {
    if !plan.recycle_s.is_empty() {
        return crate::circulation::synthesize(job, plan, trial);
    }
    let shared = job.design.get("shared").and_then(Value::as_bool);
    let modular = shared
        .unwrap_or_else(|| plan.processes.len() >= 3 && !data().heating.contains(&plan.surface));
    if modular {
        let result = compact(job, plan, trial);
        if shared.is_some() || result.is_ok() || crate::placement::explore::large(job, plan) {
            return result;
        }
    }
    let mut cells = cell::build(job, plan, trial)?;
    crate::switching::coalesce(job, plan, &mut cells, trial)?;
    let draft = floor::place(job, plan, &cells, trial)?;
    finish(job, plan, trial, cells, draft, false)
}

/// A row may have spare craft capacity while its input lane or its supplier
/// is saturated. Size the connected component at one common design rate.
fn design_plan(job: &Job, plan: &Plan) -> Plan {
    let mut factor = 1. / job.utilization;
    let mut bound = |k: &str, q: f64| {
        if !data().is_fluid(k) && q > plan::EPS {
            let belts = q / data().belt_rate(k);
            factor = factor.min((belts - plan::EPS).ceil().max(1.) / belts);
        }
    };
    for (k, &q) in &plan.outputs_s {
        bound(k, q);
    }
    if job
        .constraints
        .get("minimum_input_belts")
        .is_some_and(|v| v == true)
    {
        for (k, &q) in &plan.inputs_s {
            bound(k, q);
        }
    }
    for (k, &limit) in &job.input_limits_s {
        if let Some(&q) = plan.inputs_s.get(k) {
            if q > plan::EPS {
                factor = factor.min(limit / q);
            }
        }
    }
    let mut result = plan.clone();
    let scale = factor.max(1.);
    for op in &mut result.processes {
        op.runs_s *= scale;
    }
    for q in result
        .inputs_s
        .values_mut()
        .chain(result.outputs_s.values_mut())
    {
        *q *= scale;
    }
    result
}

fn compact(job: &Job, plan: &Plan, trial: usize) -> Answer<Candidate> {
    let demand = design_plan(job, plan);
    let joint = !data().heating.contains(&plan.surface);
    let proposal;
    let (job, graph, p) = if crate::placement::explore::large(job, &demand) {
        let (settings, g, p) = crate::placement::explore::draft(job, &demand, trial)?;
        proposal = settings;
        (&proposal, g, p)
    } else {
        let mut graph = crate::synthesis::lower(job, &demand, trial)?;
        let p = if joint {
            crate::discharge::stage(&mut graph, job, &demand)?;
            crate::placement::layout(job, &demand, &mut graph, trial)?
        } else {
            crate::placement::place(job, &demand, &graph, trial)?
        };
        (job, graph, p)
    };
    let cells = graph.blocks.into_iter().map(|block| block.cell).collect();
    let draft = floor::Draft {
        b: p.b,
        size: p.size,
        links: p.links,
        offsets: p.offsets,
    };
    finish(job, plan, trial, cells, draft, joint)
}

fn finish(
    job: &Job,
    plan: &Plan,
    trial: usize,
    cells: Vec<cell::Cell>,
    mut draft: floor::Draft,
    joint: bool,
) -> Answer<Candidate> {
    let size = draft.size;
    let b = &mut draft.b;
    let cold = data().heating.contains(&plan.surface);
    let (rounds, heating) = if cold {
        let rounds = heat::route(b, size, &draft.links, job, trial)?;
        (rounds, heat::finish(b)?)
    } else {
        let rounds = if joint {
            crate::towers::route(
                b,
                size,
                &draft.links,
                job,
                plan,
                &cells,
                &draft.offsets,
                trial,
            )?
        } else {
            fabric::route(b, size, &draft.links, job.seed.wrapping_add(trial as u32))?
        };
        b.open_spans()?;
        power::construction(b, size, job)?;
        (rounds, Value::Null)
    };
    power::install(b, size, job, &plan.surface)?;
    crate::inserters::fit(b, plan);
    let (capacity, machines) = crate::towers::capacity(b, plan, &cells, &draft.offsets)?;
    if let Some(op) = plan
        .processes
        .iter()
        .find(|op| capacity.get(&op.recipe).copied().unwrap_or_default() + plan::EPS < op.runs_s)
    {
        return Err(format!("{} 的实际塔覆盖不足", op.recipe));
    }
    let loads=plan.processes.iter().map(|op|{
        let limit=capacity[&op.recipe];
        let n=machines[&op.recipe];
        json!({"recipe":op.recipe,"machines":n,"capacity_s":limit,"runs_s":op.runs_s,"fraction":op.runs_s/limit})
    }).collect::<Vec<_>>();
    for e in &b.entities {
        if !data().allowed(&e.name, &plan.surface) {
            return Err(format!(
                "当前地表无法放置 {}",
                crate::catalog::label(&e.name)
            ));
        }
    }
    let metrics = report::estimate(b, job, plan, &heating);
    let result = Candidate {
        b: draft.b,
        metrics,
        trial,
        rounds,
        heating,
        loads: Value::Array(loads),
    };
    result.check(job, plan)?;
    Ok(result)
}

// Keep scalar scores for selection under relative tolerances. A later trial
// can move the admissible boundary, so discarding past non-winners is unsafe.
struct Score {
    trial: usize,
    metrics: Value,
}

pub struct Search {
    job: Job,
    plan: Plan,
    pub n: usize,
    pub steps: usize,
    passes: Vec<Score>,
    cached: Option<Candidate>,
    solved: usize,
    errors: Vec<String>,
}

impl Search {
    pub fn new(config: &str) -> Answer<Self> {
        let job = Job::parse(config)?;
        let plan = plan::for_layout(&job)?;
        let cold = data().heating.contains(&plan.surface);
        let steps = job.attempts.unwrap_or(if cold { 16 } else { 5 });
        Ok(Self {
            job,
            plan,
            n: 0,
            steps,
            passes: Vec::new(),
            cached: None,
            solved: 0,
            errors: Vec::new(),
        })
    }
    #[cfg(any(target_arch = "wasm32", test))]
    pub fn extend(&mut self, more: usize) -> Answer<()> {
        if more == 0 {
            return Err("追加轮数应为正整数".into());
        }
        self.steps = self.steps.checked_add(more).ok_or("累计轮数超出整数范围")?;
        Ok(())
    }

    pub fn step(&mut self) {
        if self.n >= self.steps {
            return;
        }
        match attempt(&self.job, &self.plan, self.n) {
            Ok(v) => {
                self.solved += 1;
                let mut metrics = v.metrics.clone();
                if let Some(obj) = metrics.as_object_mut() {
                    obj.retain(|_, v| v.is_number());
                }
                self.passes.push(Score {
                    trial: v.trial,
                    metrics,
                });
                self.cached = Some(v);
            }
            Err(e) => {
                if !self.errors.contains(&e) {
                    self.errors.push(e);
                }
            }
        }
        self.n += 1;
    }
    pub fn finish(&mut self) -> Answer<String> {
        if let Some(ix) = self.best_index()? {
            let layout = self.layout(ix)?;
            return Ok(layout.to_string());
        }
        {
            let errors = self
                .errors
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join("；");
            Err(format!(
                "已搜索 {} 轮，暂未找到满足约束的布局。{errors}",
                self.n
            ))
        }
    }
    fn layout(&mut self, ix: usize) -> Answer<Value> {
        let trial = self.passes[ix].trial;
        if self.cached.as_ref().is_none_or(|v| v.trial != trial) {
            self.cached = Some(attempt(&self.job, &self.plan, trial)?);
        }
        Ok(self
            .cached
            .as_ref()
            .unwrap()
            .report(&self.plan, self.n, self.solved))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn take_best(&mut self) -> Answer<Option<Value>> {
        let Some(ix) = self.best_index()? else {
            return Ok(None);
        };
        let layout = self.layout(ix)?;
        self.passes.remove(ix);
        Ok(Some(layout))
    }

    fn best_index(&self) -> Answer<Option<usize>> {
        if self.passes.is_empty() {
            return Ok(None);
        }
        let mut eligible: Vec<usize> = (0..self.passes.len()).collect();
        let mut keys = Vec::new();
        for spec in &self.job.optimize {
            let (k, tolerance) = if let Some(k) = spec.as_str() {
                (k, 0.)
            } else if let Some(x) = spec.as_object().filter(|v| v.len() == 1) {
                let (k, v) = x.iter().next().unwrap();
                (
                    k.as_str(),
                    v.as_f64()
                        .filter(|t| *t >= 0.)
                        .ok_or("优化容差应为非负数")?,
                )
            } else {
                return Err("优化顺序需要指标名或带相对容差的指标".into());
            };
            keys.push((k, tolerance));
        }
        if keys.is_empty() {
            keys.push((self.job.objective.as_str(), 0.));
        }
        keys.extend([
            ("area", 0.),
            ("belt_entities", 0.),
            ("pipe_entities", 0.),
            ("interface_width", 0.),
            ("arms", 0.),
            ("cost", 0.),
            ("underground", 0.),
        ]);
        for (name, tol) in keys {
            if name == "occupancy" || name == "used_fraction" {
                // Extra hardware alone can raise the occupied fraction on the same floor.
                let resources = eligible
                    .iter()
                    .map(|&i| {
                        let v = &self.passes[i];
                        [
                            "area",
                            "arms",
                            "machines",
                            "beacons",
                            "belt_entities",
                            "pipe_entities",
                            "cost_index",
                        ]
                        .map(|k| v.metrics[k].as_f64().unwrap())
                    })
                    .collect::<Vec<_>>();
                let mut idx = 0;
                eligible.retain(|_| {
                    let current = resources[idx];
                    idx += 1;
                    !resources.iter().any(|other| {
                        *other != current && other.iter().zip(current).all(|(u, v)| *u <= v)
                    })
                });
            }
            let best = eligible
                .iter()
                .map(|&i| report::score(&self.passes[i].metrics, name))
                .try_fold(f64::INFINITY, |x, y| y.map(|y| x.min(y)))?;
            let limit = best + best.abs() * tol + 1e-9;
            eligible.retain(|&i| {
                report::score(&self.passes[i].metrics, name).is_ok_and(|x| x <= limit)
            });
        }
        let &winner = eligible.first().ok_or("没有候选满足全部优化条件")?;
        Ok(Some(winner))
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn repair(config: &str, layout: &Value, feedback: &Value) -> Answer<Option<Value>> {
    let job = Job::parse(config)?;
    if job.discharge == "straight" || feedback["passed"] == true {
        return Ok(None);
    }
    let trial = layout["search"]["trial"].as_u64().ok_or("缺少候选编号")? as usize;
    let plan = plan::for_layout(&job)?;
    let mut candidate = attempt(&job, &plan, trial)?;
    let previous = &layout["search"]["repair"];
    let Some(changes) = crate::discharge::repair(&mut candidate.b, previous, feedback)? else {
        return Ok(None);
    };
    candidate.metrics = report::estimate(&candidate.b, &job, &plan, &candidate.heating);
    candidate.check(&job, &plan)?;
    let mut result = candidate.report(
        &plan,
        layout["search"]["attempts"].as_u64().unwrap_or(1) as usize,
        layout["search"]["solved"].as_u64().unwrap_or(1) as usize,
    );
    result["search"]["repair"] = changes;
    Ok(Some(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_resumes_at_the_next_trial() {
        let mut search =
            Search::new(r#"{"per_min":{"iron-gear-wheel":120},"raw":["iron-plate"],"attempts":1}"#)
                .unwrap();
        search.step();
        assert_eq!(search.n, 1);
        assert!(search.extend(0).is_err());
        assert!(search.extend(usize::MAX).is_err());
        assert_eq!(search.steps, 1);
        search.extend(1).unwrap();
        search.step();
        assert_eq!(search.n, 2);
        let layout: Value = serde_json::from_str(&search.finish().unwrap()).unwrap();
        assert_eq!(layout["search"]["attempts"], 2);
    }
}
