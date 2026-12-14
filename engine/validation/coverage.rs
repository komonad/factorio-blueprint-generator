//! Exercise one deterministic crafting step per case. The planning catalog
//! supplies exact machine, burner and catalyst quantities before routing.
#[path = "matrix.rs"]
mod matrix;
use super::{
    digest, equivalent, integer, lab, measure, num, review, rows, text, Options, Result, Spec,
    CONTROL,
};
use crate::{
    catalog::{data, Map, Rates},
    linear::{decimal, scalar, whole},
    plan::{Job, Scope},
};
pub use matrix::coverage_csv;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeSet, VecDeque},
    fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize, Default)]
#[serde(default)]
struct Selection {
    surface: Option<String>,
    recipes: Option<Vec<String>>,
    attempts: Option<usize>,
    offline: bool,
    evidence: Option<bool>,
    checkpoint: Option<PathBuf>,
}

struct Example {
    name: String,
    site: String,
    key: String,
    config: Value,
    rates: Rates,
}

fn examples(selection: &Selection, options: &Value) -> Result<Vec<Example>> {
    let db = data();
    let mode = selection.surface.as_deref().unwrap_or("auto");
    let sites = match mode {
        "all" | "auto" => db.site_order.clone(),
        k if db.surfaces.contains_key(k) => vec![k.into()],
        k => return Err(format!("未知地表 {k}")),
    };
    let attempts = selection.attempts.unwrap_or(16);
    if attempts == 0 {
        return Err("布局轮数应为正整数".into());
    }
    let mut seen = BTreeSet::new();
    let mut result = Vec::new();
    for site in sites {
        let mut base = json!({"surface":site,"attempts":attempts});
        for k in [
            "levels",
            "towers",
            "seed",
            "objective",
            "power",
            "optimize",
            "constraints",
            "design",
            "floor",
            "allocation",
            "discharge",
        ] {
            if let Some(v) = options.get(k) {
                base[k] = v.clone();
            }
        }
        let job = Job::parse(&base.to_string())?;
        let scope = Scope::new(&job, &site)?;
        for (name, step) in scope.choices {
            if selection
                .recipes
                .as_ref()
                .is_some_and(|v| !v.contains(&name))
                || mode == "auto" && seen.contains(&name)
                || db.machines[&step.machine].planning_only
                || step.outputs.is_empty()
                || step.outputs.keys().filter(|k| !db.is_fluid(k)).count() > 1
                || step
                    .outputs
                    .keys()
                    .any(|item| step.inputs.contains_key(item))
            {
                continue;
            }
            // At most five crafts/s and three quarters of one belt per solid.
            let bound = step
                .inputs
                .iter()
                .chain(&step.outputs)
                .filter(|(k, _)| !db.is_fluid(k))
                .map(|(item, amount)| decimal(db.belt_rate(item)) * whole(45) / amount)
                .fold(whole(300), std::cmp::min);
            let crafts = whole(bound.to_integer());
            if crafts <= whole(0) {
                return Err(format!("配方单次吞吐量超过测试带宽 · {name}"));
            }
            let mut cfg = base.clone();
            let mut rates = Rates::new();
            for (k, q) in &step.outputs {
                let amount = q * &crafts;
                cfg["per_min"][k] = json!(amount.to_string());
                cfg["recipes"][k] = json!(name);
                rates.insert(k.clone(), scalar(&(amount / whole(60))));
            }
            cfg["raw"] = json!(step.inputs.keys().collect::<Vec<_>>());
            let key = if mode == "all" {
                format!("{site}/{name}")
            } else {
                name.clone()
            };
            seen.insert(name.clone());
            result.push(Example {
                name,
                site: site.clone(),
                key,
                config: cfg,
                rates,
            });
        }
    }
    if let Some(k) = selection
        .recipes
        .iter()
        .flatten()
        .find(|k| !seen.contains(*k))
    {
        return Err(format!("地表无符合单步测试条件的配方 · {k}"));
    }
    if result.is_empty() {
        return Err("没有可测配方".into());
    }
    Ok(result)
}

fn save(file: &Path, value: &Value) -> Result<()> {
    let temp = file.with_extension("tmp");
    let bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    fs::write(&temp, bytes)
        .and_then(|_| fs::rename(&temp, file))
        .map_err(|e| format!("{} · {e}", file.display()))
}

struct Archive {
    root: Option<PathBuf>,
    evidence: bool,
    summary: Value,
    counts: Map<usize>,
}

impl Archive {
    fn new(selection: &Selection, options: &Value, n: usize) -> Result<Self> {
        if let Some(root) = &selection.checkpoint {
            fs::create_dir_all(root).map_err(|e| format!("{} · {e}", root.display()))?;
            if fs::read_dir(root)
                .map_err(|e| e.to_string())?
                .next()
                .is_some()
            {
                return Err("检查点目录须为空".into());
            }
        }
        let summary = json!({"game":data().version,"native":options["native"],"seconds":options["seconds"],
            "offline":selection.offline,"strict":options.get("strict").cloned().unwrap_or(json!(true)),
            "attempts":selection.attempts.unwrap_or(16),"total":n,"completed":0,"counts":{},"recipes":{},
            "control_sha256":digest(CONTROL.as_bytes()),"warmup_by_surface":{}});
        Ok(Self {
            root: selection.checkpoint.clone(),
            evidence: selection.evidence.unwrap_or(true),
            summary,
            counts: Map::new(),
        })
    }

    fn record(
        &mut self,
        example: Example,
        mut row: Value,
        layout: Option<Value>,
        measurement: Option<Value>,
    ) -> Result<()> {
        let status = text(&row["status"])?;
        *self.counts.entry(status.into()).or_default() += 1;
        if self.evidence {
            let mut evidence = json!({"job":example.config});
            if let Some(v) = layout {
                evidence["layout"] = v;
            }
            if let Some(v) = measurement {
                evidence["measurement"] = v;
                evidence["options"] = json!(Options::parse(&row["options"])?);
            }
            if let Some(root) = &self.root {
                let dir = root.join(&example.site).join(&example.name);
                fs::create_dir_all(&dir).map_err(|e| format!("{} · {e}", dir.display()))?;
                for (key, v) in evidence.as_object().unwrap() {
                    save(&dir.join(format!("{key}.json")), v)?;
                }
                row["directory"] = json!(format!("{}/{}", example.site, example.name));
            } else {
                row["evidence"] = evidence;
            }
        }
        self.summary["recipes"][example.key] = row;
        Ok(())
    }

    fn checkpoint(&mut self) -> Result<()> {
        let n = self.counts.values().sum::<usize>();
        self.summary["counts"] = json!(self.counts);
        self.summary["completed"] = json!(n);
        self.summary["complete"] = json!(self.summary["total"] == n);
        if self.summary["offline"] == false {
            self.summary["passed"] =
                json!(self.summary["complete"] == true && self.counts.get("passed") == Some(&n));
        }
        if let Some(root) = &self.root {
            save(&root.join("coverage.json"), &self.summary)?;
        }
        Ok(())
    }
}

struct Draft {
    example: Example,
    row: Value,
    layout: Value,
}

fn draft(example: &Example) -> Result<(Value, Spec)> {
    let generated = crate::generate(&example.config.to_string())?;
    let mut layout: Value = serde_json::from_str(&generated).map_err(|e| e.to_string())?;
    let processes = rows(&layout["processes"])?;
    if processes.len() != 1
        || processes[0]["recipe"] != example.name
        || !equivalent(&layout["outputs_s"], &json!(example.rates))
    {
        return Err("计划中的配方或吞吐量与测试不符".into());
    }
    layout["id"] = json!(example.key);
    let spec = Spec::build(&layout, &example.key)?;
    Ok((layout, spec))
}

fn isolated(report: &Value, index: usize) -> Result<Value> {
    let mut c = rows(&report["cases"])?
        .get(index)
        .ok_or("实测记录缺失")?
        .clone();
    let mut single = report.clone();
    if let Some(proof) = c.as_object_mut().and_then(|o| o.remove("replicas")) {
        single["replicas"] = proof;
    }
    single["passed"] = c["passed"].clone();
    single["strict_passed"] = c["strict_passed"].clone();
    single["cases"] = json!([c]);
    Ok(single)
}

fn observe(archive: &mut Archive, batch: Vec<Draft>, options: &Value) -> Result<()> {
    let layouts = batch.iter().map(|d| d.layout.clone()).collect::<Vec<_>>();
    let report = measure(&layouts, options);
    if report.is_err() && batch.len() > 1 {
        // Isolate commissioning faults without invalidating independent planets.
        for d in batch {
            observe(archive, vec![d], options)?;
        }
        return Ok(());
    }
    for (
        i,
        Draft {
            example,
            mut row,
            layout,
        },
    ) in batch.into_iter().enumerate()
    {
        let mut result = None;
        match &report {
            Err(msg) => {
                row["status"] = json!("invalid");
                row["error"] = json!(msg);
            }
            Ok(full) => {
                let single = isolated(full, i)?;
                let c = &single["cases"][0];
                let mut outputs = json!({});
                for o in rows(&c["outputs"])? {
                    let k = text(&o["name"])?;
                    outputs[k] = json!({"mean_s":num(&o["rate"])?,"minimum":o["minimum"],"maximum":o["maximum"],
                        "strict_failures":integer(&o["strict_failures"])?});
                }
                row["outlets"] = outputs;
                row["strict_passed"] = single["strict_passed"].clone();
                row["warmup"] = single["warmup"].clone();
                if !rows(&c["errors"])?.is_empty() {
                    row["status"] = json!("invalid");
                    row["errors"] = c["errors"].clone();
                } else {
                    let summary = review(std::slice::from_ref(&layout), &single, options)?;
                    row["status"] = json!(if summary["passed"] == true {
                        "passed"
                    } else {
                        "shortfall"
                    });
                }
                result = Some(single);
            }
        }
        archive.record(example, row, Some(layout), result)?;
    }
    Ok(())
}

/// Exercise isolated recipes. A surface name covers that site, `all` tests
/// every eligible site, and `auto` chooses one eligible site per recipe.
/// A checkpoint directory receives the index plus independently auditable cases.
pub fn coverage(options: &Value) -> Result<Value> {
    let selection: Selection =
        serde_json::from_value(options.clone()).map_err(|e| format!("配方测试配置错误 · {e}"))?;
    let mut flags = options.clone();
    let fields = flags.as_object_mut().ok_or("配方测试参数应为对象")?;
    fields.entry("job").or_insert(json!("coverage"));
    fields.entry("native").or_insert(json!(true));
    fields.entry("seconds").or_insert(json!(60));
    let cfg = Options::parse(&flags)?;
    if !cfg.shipments.is_null() {
        return Err("单步测试不包含联运".into());
    }
    let generated = examples(&selection, &flags)?;
    if !selection.offline {
        lab::locate()?;
    }
    let mut archive = Archive::new(&selection, &flags, generated.len())?;
    // Case-level options must remain independent of the size and location of the batch.
    if let Some(flags) = flags.as_object_mut() {
        flags.remove("recipes");
        flags.remove("checkpoint");
    }
    let mut queues = std::collections::BTreeMap::<(String, String), Map<VecDeque<Example>>>::new();
    for e in generated {
        let t = options.get("warmup").cloned().unwrap_or_else(|| {
            if data().heating.contains(&e.site) {
                json!(660)
            } else {
                json!(90)
            }
        });
        archive.summary["warmup_by_surface"][&e.site] = t.clone();
        queues
            .entry((
                t.to_string(),
                if t == "auto" && data().heating.contains(&e.site) {
                    e.site.clone()
                } else {
                    String::new()
                },
            ))
            .or_default()
            .entry(e.site.clone())
            .or_default()
            .push_back(e);
    }
    archive.checkpoint()?;
    for ((warmup, _), mut sites) in queues {
        flags["warmup"] = serde_json::from_str(&warmup).map_err(|e| e.to_string())?;
        while sites.values().any(|q| !q.is_empty()) {
            let mut batch = Vec::new();
            for e in sites.values_mut().filter_map(VecDeque::pop_front) {
                let mut row =
                    json!({"surface":e.site,"recipe":e.name,"targets_s":e.rates,"options":flags});
                match draft(&e) {
                    Err(msg) => {
                        row["status"] = json!("unrouted");
                        row["error"] = json!(msg);
                        archive.record(e, row, None, None)?;
                    }
                    Ok((layout, spec)) => {
                        row["area"] = layout["metrics"]["area"].clone();
                        row["blueprint_sha256"] = json!(spec.checksum);
                        if selection.offline {
                            row["status"] = json!("draft");
                            archive.record(e, row, Some(layout), None)?;
                        } else {
                            batch.push(Draft {
                                example: e,
                                row,
                                layout,
                            });
                        }
                    }
                }
            }
            if !batch.is_empty() {
                observe(&mut archive, batch, &flags)?;
                flags["fresh"] = json!(false);
            }
            archive.checkpoint()?;
        }
    }
    Ok(archive.summary)
}
