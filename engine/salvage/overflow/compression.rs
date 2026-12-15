//! A single-ingredient assembler can feed a recycler through a short arm.
//! A separate arm puts its only reclaim back into the same assembler.

use super::{Answer, Bank, Board, Job, Rates, BIN, BULK, E, EPS, N, P, RECYCLER, S, W};
use crate::board::{modules, Entity};
use crate::inserters::{hand_capacity, throughput};
use crate::linear::{decimal, scalar};
use serde_json::json;

struct Loop {
    input: String,
    recipe: String,
    output: String,
    reverse: String,
    machine: String,
    assembly: usize,
    recovery: usize,
    capacity: f64,
}

pub(super) struct Layout {
    bank: Bank,
    stage: Option<Loop>,
}

fn setup(job: &Job, key: &str, tool: &str, rate: f64) -> Option<(usize, f64)> {
    if job.buildings.get(key).is_some_and(|fixed| fixed != tool)
        || job.productivity_modules.get(key).is_some_and(|&n| n > 0)
        || job
            .equipment
            .get(key)
            .is_some_and(|options| !options.get(tool).is_some_and(|v| v.contains(&0)))
    {
        return None;
    }
    let db = job.rules();
    let m = &db.machines[tool];
    let fixed = job.speed_override(key);
    (0..=m.slots).find_map(|n| {
        if fixed.is_some_and(|v| v != n) {
            return None;
        }
        let speed =
            m.speed * job.quality.machines.multiplier(db) * job.modules.speed_factor(db, 0, n, 0.);
        let capacity = speed / db.recipes[key].time;
        (capacity * job.utilization.min(0.75) + EPS >= rate).then_some((n, capacity))
    })
}

impl Loop {
    fn candidates(rates: &Rates, job: &Job) -> Vec<Self> {
        let db = job.rules();
        let site = Some(job.surface.as_str());
        let (swing, single) = job.quality.build(job.modules, || {
            let swing = throughput(BULK, "direct") / hand_capacity(BULK) as f64;
            (swing, throughput(BULK, "feed-running-single"))
        });
        let duty = job.utilization.min(0.75);
        let occupied = rates
            .iter()
            .map(|(k, q)| q / db.stack(k).min(4) as f64)
            .sum::<f64>();
        let free = (db.belts["turbo"].speed * 480. - occupied).max(0.);
        let mut loops = vec![];
        for (name, op) in &db.recipes {
            let ([(input, qty)], [(output, made)]) = (&op.inputs[..], &op.outputs[..]) else {
                continue;
            };
            let Some(&rate) = rates.get(input) else {
                continue;
            };
            // Even if every other material arrives fully stacked, the belt
            // has at most this many positions left for this ingredient.
            let positions = free + rate / db.stack(input).min(4) as f64;
            let pickup = (swing * (rate / positions).max(1.)).min(single);
            if rate <= EPS
                || rate > 2. * pickup * duty
                || qty <= made
                || db.is_fluid(output)
                || db.spoil_ticks.contains_key(output)
                || job.recipes.get(output).is_some_and(|key| key != name)
            {
                continue;
            }
            let tools = db.options(op, site);
            if !db.exclusion(op, site, false, &tools).is_empty() {
                continue;
            }
            let reverse = format!("{output}-recycling");
            let Some(back) = db.recipes.get(&reverse) else {
                continue;
            };
            let [(item, amount)] = &back.outputs[..] else {
                continue;
            };
            let reverse_tools = db.options(back, site);
            if item != input
                || !matches!(&back.inputs[..], [(k, v)] if k == output && *v == 1.)
                || !reverse_tools.contains(&RECYCLER)
                || !db
                    .exclusion_with_recovery(back, site, true, &reverse_tools, true)
                    .is_empty()
            {
                continue;
            }
            let bonus = |recipe: &str, tool: &str| {
                let tech = db.bonus.get(recipe).map_or(0., |(key, n)| {
                    *n * job.levels.get(key).copied().unwrap_or_default() as f64
                });
                decimal(1. + (tech + db.machines[tool].prod).min(db.recipes[recipe].limit))
            };
            let returned = scalar(&back.output(item, *amount, &bonus(&reverse, RECYCLER)));
            for tool in tools {
                let m = &db.machines[tool];
                if m.size != 3 || m.automatic || m.burner.is_some() || m.planning_only {
                    continue;
                }
                let product = scalar(&op.output(output, *made, &bonus(name, tool)));
                // Net feed excludes everything carried back from the return
                // chest. Every product still traverses the recycler.
                let net = qty - product * returned;
                if net <= EPS || product <= 0. {
                    continue;
                }
                let runs = rate / net;
                let count = runs * product;
                let moves = count.max(count * returned);
                if moves > swing * duty {
                    continue;
                }
                let Some((assembly, forming)) = setup(job, name, tool, runs) else {
                    continue;
                };
                let Some((recovery, breaking)) = setup(job, &reverse, RECYCLER, count) else {
                    continue;
                };
                let limit = forming.min(breaking.min(swing / returned.max(1.)) / product);
                loops.push(Self {
                    input: input.clone(),
                    recipe: name.clone(),
                    output: output.clone(),
                    reverse: reverse.clone(),
                    machine: tool.into(),
                    assembly,
                    recovery,
                    capacity: (limit * net).min(2. * pickup),
                });
            }
        }
        loops
    }

    fn build(&self, b: &mut Board, p: P) -> Answer<()> {
        for (tool, recipe, cargo, pos, slots) in [
            (
                self.machine.as_str(),
                &self.recipe,
                &self.output,
                P(1, 2),
                self.assembly,
            ),
            (RECYCLER, &self.reverse, &self.input, P(5, 4), self.recovery),
        ] {
            let attrs = if slots == 0 {
                json!({})
            } else {
                json!({"items":modules(0,slots,4)})
            };
            let mut e = Entity::new(tool, p + pos, N, attrs);
            e.recipe = recipe.clone();
            e.cargo.push(cargo.clone());
            b.insert(e)?;
        }
        b.add(BIN, p + P(4, 1), N, json!({}))?;
        b.tag(p + P(4, 1), &self.input);
        for (pos, d, item) in [
            (P(1, 0), N, &self.input),
            (P(2, 0), N, &self.input),
            (P(3, 1), E, &self.input),
            (P(3, 2), W, &self.output),
        ] {
            b.add(BULK, p + pos, d, json!({}))?;
            b.tag(p + pos, item);
        }
        Ok(())
    }
}

impl Layout {
    fn offset(&self) -> i32 {
        if self.stage.is_none() {
            0
        } else if self.bank.pairs % 2 == 1 && self.bank.gaps == 0 {
            4
        } else {
            6
        }
    }

    pub(super) fn size(&self) -> P {
        self.bank.size() + P(self.offset(), 0)
    }

    // Each pair or compression loop has two machines. A gated pair wires
    // its two chests and each belt hand in a chain.
    fn score(&self) -> (usize, usize, i32, usize, usize) {
        let n = self.bank.pairs as usize;
        let arms = self.bank.arms as usize;
        let unit = usize::from(self.stage.is_some());
        let extra = self.stage.as_ref().map_or(0, |s| s.assembly + s.recovery);
        (
            n + unit,
            n * (arms + 1),
            self.size().0,
            n * (arms + 2) + 4 * unit,
            n * self.bank.slots.iter().sum::<usize>() + extra,
        )
    }

    pub(super) fn plan(rates: &Rates, job: &Job) -> Answer<Self> {
        let mut best = Self {
            bank: Bank::plan(rates, job)?,
            stage: None,
        };
        if rates.len() < 2 || best.bank.pairs < 2 {
            return Ok(best);
        }
        let width = best.size().0;
        for stage in Loop::candidates(rates, job) {
            let mut rest = rates.clone();
            rest.remove(&stage.input);
            let Ok(bank) = Bank::plan(&rest, job) else {
                continue;
            };
            let candidate = Self {
                bank,
                stage: Some(stage),
            };
            let score = candidate.score();
            let limit = |v: &Self| {
                v.stage
                    .as_ref()
                    .map_or(f64::INFINITY, |s| s.capacity / rates[&s.input])
            };
            if candidate.size().0 <= width
                && (score < best.score()
                    || score == best.score() && limit(&candidate) > limit(&best))
            {
                best = candidate;
            }
        }
        Ok(best)
    }

    pub(super) fn build(&self, b: &mut Board, start: P, rates: &Rates) -> Answer<()> {
        let stage = self.stage.is_some();
        let mut belt = |x, y, d| -> Answer<()> {
            let p = start + P(x, y);
            b.belt(p, d)?;
            for (k, &q) in rates {
                if q > 0. {
                    b.tag(p, k);
                }
            }
            Ok(())
        };
        if stage {
            belt(0, 0, N)?;
            for x in 0..=3 {
                belt(x, -1, if x == 3 { S } else { E })?;
            }
        }
        for x in (if stage { 3 } else { 0 })..self.size().0 {
            belt(x, 0, E)?;
        }
        if let Some(unit) = &self.stage {
            unit.build(b, start)?;
        }
        // The unpaired bank occupies the top side above the return chest.
        self.bank.towers(b, start + P(self.offset(), 0))?;
        let odd = i32::from(stage && self.bank.pairs % 2 == 1 && self.bank.gaps == 0);
        for i in 0..self.bank.pairs {
            let x = self.offset() + self.bank.column((i + odd) / 2);
            self.bank.pair(b, start + P(x, 0), i % 2 == 0, rates)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::data;

    #[test]
    fn single_ingredient_loop_fits_inside_the_mixed_bank() -> Answer<()> {
        let job = Job::parse(r#"{"surface":"fulgora","beacons":false}"#)?;
        let r = &data().recipes["scrap-recycling"];
        let rates = r
            .outputs
            .iter()
            .map(|(k, n)| (k.clone(), scalar(&r.output(k, *n, &decimal(192.)))))
            .collect::<Rates>();
        let direct = Bank::plan(&rates, &job)?;
        let layout = Layout::plan(&rates, &job)?;
        let stage = layout.stage.as_ref().unwrap();
        assert_eq!(stage.input, "steel-plate");
        assert_eq!(stage.recipe, "steel-chest");
        assert_eq!((stage.assembly, stage.recovery), (0, 0));
        assert!(layout.size().0 <= direct.size().0);
        assert!(layout.bank.pairs + 1 < direct.pairs);
        let mut board = Board::default();
        let p = P(-21, 8);
        let size = super::super::build(&mut board, p, &rates, &job)?;
        assert_eq!(size, layout.size());
        assert!(board.occ.keys().all(|&q| {
            let offset = q - p;
            (0..size.0).contains(&offset.0) && offset.1.abs() <= size.1 / 2
        }));
        let tail = p + P(size.0 - 1, 0);
        assert!(board
            .entities
            .iter()
            .any(|e| e.name == BULK && e.pos.step(e.d, 1) == tail));
        Ok(())
    }

    #[test]
    fn loop_adapts_to_recipe_machine_and_ingredient_limits() -> Answer<()> {
        let mut job = Job::parse("{}")?;
        job.machine_modules = false;
        let mut rates = Rates::from([("iron-plate".into(), 10.), ("solid-fuel".into(), 3.)]);
        let layout = Layout::plan(&rates, &job)?;
        let stage = layout.stage.as_ref().unwrap();
        assert_eq!(stage.input, "iron-plate");
        assert_eq!(stage.recipe, "iron-chest");
        job.buildings
            .insert("iron-chest".into(), "assembling-machine-2".into());
        assert_eq!(
            Layout::plan(&rates, &job)?.stage.unwrap().machine,
            "assembling-machine-2"
        );
        job.recipes
            .insert("iron-chest".into(), "another-source".into());
        assert!(Layout::plan(&rates, &job)?
            .stage
            .is_none_or(|u| u.recipe != "iron-chest"));
        job.recipes.clear();
        rates.insert("iron-plate".into(), 80.);
        assert!(Layout::plan(&rates, &job)?.stage.is_none());
        Ok(())
    }
}
