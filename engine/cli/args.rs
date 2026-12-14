//! Parse command-line overrides before merging them into the JSON input.
use super::{json, Result, Value};
use std::path::PathBuf;

const PLAN: &[&str] = &[
    "game",
    "surface",
    "expected",
    "byproducts",
    "spm",
    "target",
    "raw",
    "objective",
    "planner",
    "oil",
    "discharge",
    "attempts",
    "keep",
    "sample",
    "seed",
    "max_interface",
    "max_depth",
    "max_arms",
    "max_entities",
    "max_cost",
    "switches",
    "utilization",
    "towers",
];
const QUERY: &[&str] = &[
    "game", "surface", "query", "produces", "uses", "expected", "all",
];
const NETWORK: &[&str] = &["objective", "byproducts", "expected", "attempts"];
const FEEDBACK: &[&str] = &["candidates", "repair"];
const MEASUREMENT: &[&str] = &[
    "warmup",
    "seconds",
    "period",
    "strict",
    "copies",
    "native",
    "fresh",
    "job",
    "orbit",
    "clear_asteroids",
    "activity",
    "arm_activity",
    "surface_activity",
    "stall",
    "id",
];
const MATRIX: &[&str] = &[
    "surface",
    "recipes",
    "attempts",
    "offline",
    "evidence",
    "seed",
    "objective",
    "towers",
];
const ARRAY: &[&str] = &[
    "cols",
    "rows",
    "dx",
    "dy",
    "rounds",
    "timed",
    "consecutive_s",
    "repeats",
    "profile",
    "diagnose",
    "baseline",
    "seed",
];
const FIXTURE: &[&str] = &[
    "methods", "side", "start", "ticks", "repeats", "profiles", "seed", "job", "fresh",
];

pub const HELP: &str = r#"Factorio Blueprint Generator
  fbg catalog | doctor | payload ITEM
  fbg recipes [QUERY|FILE] [--game GAME] [--surface SITE] [--produces ITEM] [--uses ITEM] [--all]
  fbg plan [FILE] [--target ITEM=RATE ...] [--planner fixed|auto|milp] [--objective NAME]
  fbg generate [FILE] [--attempts N] [--verify [--candidates N] [--sample N] [--no-repair]] [-o DIR]
  fbg network FILE [--generate] [--verify] [-o DIR]
  fbg inspect BLUEPRINT                 Substation and beacon geometry
  fbg validate LAYOUT | fbg verify-network NETWORK
  fbg measure LAYOUT ... [--copies N]
  fbg benchmark LAYOUT ... [--copies N] [--repeats N]
  fbg review REPORT [LAYOUT ...] | audit REPORT [LAYOUT ...]
  fbg coverage [FILE] [--surface auto|all|SITE] [--recipe NAME ...] [--offline] [-o DIR]
  fbg coverage-csv DIR [-o FILE.csv]
  fbg microbenchmark [FILE] [--method NAME ...] [--side N] [--ticks N]

Use - for standard input. Unless -o is given, output goes to standard output.
Measurement options include --options FILE, --warmup auto|N, --seconds N, --native,
--period auto|N (default auto), --strict, --mean, --copies N, --stall START END, --job NAME and --fresh.
Exit codes are 0 for success, 1 for errors and 2 for unmet criteria. Review accepts
consistent observations with shortfalls. See docs/runtime.md for examples."#;

#[derive(Debug)]
pub struct Args {
    pub op: String,
    pub paths: Vec<PathBuf>,
    pub output: Option<PathBuf>,
    pub options: Option<PathBuf>,
    pub config: Value,
    pub runtime: Value,
    pub verify: bool,
    pub generate: bool,
}

fn number(s: &str, flag: &str) -> Result<u64> {
    s.parse().map_err(|_| format!("{flag} 需要非负整数"))
}

fn single<T>(slot: &mut Option<T>, value: T, key: &str) -> Result<()> {
    if slot.replace(value).is_some() {
        return Err(format!("重复参数 {key}"));
    }
    Ok(())
}

fn boolean(key: &str) -> bool {
    matches!(
        key,
        "expected"
            | "byproducts"
            | "switches"
            | "strict"
            | "native"
            | "fresh"
            | "clear_asteroids"
            | "activity"
            | "arm_activity"
            | "surface_activity"
            | "all"
            | "offline"
            | "evidence"
            | "profile"
            | "diagnose"
            | "baseline"
            | "repair"
    )
}

fn accepts(op: &str, key: &str) -> bool {
    match op {
        "recipes" => QUERY.contains(&key),
        "plan" => PLAN.contains(&key),
        "generate" => PLAN.contains(&key) || MEASUREMENT.contains(&key) || FEEDBACK.contains(&key),
        "network" | "verify-network" => NETWORK.contains(&key) || MEASUREMENT.contains(&key),
        "coverage" => MATRIX.contains(&key) || MEASUREMENT.contains(&key),
        "benchmark" => ARRAY.contains(&key) || MEASUREMENT.contains(&key),
        "microbenchmark" => FIXTURE.contains(&key),
        "validate" | "verify" | "measure" | "review" | "audit" => MEASUREMENT.contains(&key),
        _ => false,
    }
}

impl Args {
    pub fn parse(args: Vec<String>) -> Result<Self> {
        let mut iter = args.into_iter();
        let op = iter.next().unwrap_or_else(|| "help".into());
        let mut out = Self {
            op,
            paths: vec![],
            output: None,
            options: None,
            config: json!({}),
            runtime: json!({}),
            verify: false,
            generate: false,
        };
        let mut only = false;
        while let Some(arg) = iter.next() {
            if arg == "--" {
                out.paths.extend(iter.map(PathBuf::from));
                break;
            }
            if arg == "-" || !arg.starts_with('-') {
                out.paths.push(arg.into());
                continue;
            }
            let (flag, mut inline) = match arg.split_once('=') {
                Some((k, v)) => (k, Some(v.to_owned())),
                None => (arg.as_str(), None),
            };
            let mut next = || {
                inline
                    .take()
                    .or_else(|| iter.next())
                    .filter(|s| !s.starts_with("--") && s != "-o")
                    .ok_or_else(|| format!("{flag} 缺少参数"))
            };
            match flag {
                "-h" | "--help" => {
                    out.op = "help".into();
                    return Ok(out);
                }
                "-o" | "--out" | "--output" => {
                    single(&mut out.output, PathBuf::from(next()?), flag)?;
                    continue;
                }
                "--options" if accepts(&out.op, "job") => {
                    single(&mut out.options, PathBuf::from(next()?), flag)?;
                    continue;
                }
                "--verify"
                    if matches!(out.op.as_str(), "generate" | "network") && !arg.contains('=') =>
                {
                    out.verify = true;
                    continue;
                }
                "--generate" if out.op == "network" && !arg.contains('=') => {
                    out.generate = true;
                    continue;
                }
                "--layout-only"
                    if matches!(out.op.as_str(), "generate" | "network") && !arg.contains('=') =>
                {
                    only = true;
                    continue;
                }
                "--json"
                    if matches!(out.op.as_str(), "recipes" | "doctor" | "inspect")
                        && !arg.contains('=') =>
                {
                    continue
                }
                _ => {}
            }
            let key = flag
                .strip_prefix("--")
                .ok_or_else(|| format!("未知选项 {flag}"))?;
            let (key, enabled) = match key.strip_prefix("no-") {
                Some(k) => (k, false),
                None if key == "mean" => ("strict", false),
                None => (key, true),
            };
            let key = match key {
                "hands" => "arm_activity".into(),
                "recipe" => "recipes".into(),
                "method" => "methods".into(),
                k => k.replace('-', "_"),
            };
            if !accepts(&out.op, &key) || !enabled && !boolean(&key) {
                return Err(format!("{} 不支持选项 {flag}", out.op));
            }
            let field = if MEASUREMENT.contains(&key.as_str())
                || FEEDBACK.contains(&key.as_str())
                || matches!(out.op.as_str(), "benchmark" | "microbenchmark" | "coverage")
            {
                &mut out.runtime
            } else {
                &mut out.config
            };
            if key == "target" {
                let spec = next()?;
                let (name, n) = spec
                    .split_once('=')
                    .filter(|(k, n)| !k.is_empty() && !n.is_empty())
                    .ok_or("--target 应为 ITEM=PER_MIN")?;
                if field["per_min"].get(name).is_some() {
                    return Err(format!("重复目标 {name}"));
                }
                field["per_min"][name] = json!(n);
                continue;
            }
            if key == "recipes" || key == "methods" {
                let mut names = field[&key].take().as_array().cloned().unwrap_or_default();
                for item in next()?.split(',').map(str::trim) {
                    if item.is_empty() || names.iter().any(|s| s == item) {
                        return Err(format!("{flag} 名称为空或重复"));
                    }
                    names.push(json!(item));
                }
                field[&key] = json!(names);
                continue;
            }
            if (key == "period" && field.get("strict").is_some())
                || (key == "strict" && field.get("period").is_some())
            {
                return Err("--period 与 --strict 或 --mean 不能同时设置".into());
            }
            if field.get(&key).is_some() {
                return Err(format!("重复参数 {flag}"));
            }
            field[&key] = if boolean(&key) {
                if arg.contains('=') {
                    return Err(format!("{flag} 无需参数"));
                }
                json!(enabled)
            } else {
                let v = next()?;
                match key.as_str() {
                    "stall" => json!([number(&v, flag)?, number(&next()?, flag)?]),
                    "warmup" | "period" if v == "auto" => json!(v),
                    "raw" => json!(v
                        .split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()),
                    "spm" | "max_cost" | "utilization" => json!(v
                        .parse::<f64>()
                        .ok()
                        .filter(|n| n.is_finite())
                        .ok_or_else(|| format!("{flag} 需要有限数值"))?),
                    "game" | "surface" | "planner" | "objective" | "oil" | "discharge"
                    | "query" | "produces" | "uses" | "orbit" | "job" | "id" => json!(v),
                    _ => json!(number(&v, flag)?),
                }
            };
        }
        if out.config.get("spm").is_some() && out.config.get("per_min").is_some() {
            return Err("--target 与 --spm 不能一起使用".into());
        }
        if only && out.verify {
            return Err("--layout-only 与 --verify 不能一起使用".into());
        }
        if !out.verify && FEEDBACK.iter().any(|key| out.runtime.get(key).is_some()) {
            return Err("--candidates 和 --no-repair 需要启用 --verify".into());
        }
        out.generate |= out.op == "network" && (out.verify || only);
        let count = out
            .paths
            .iter()
            .chain(out.options.iter())
            .filter(|p| p.as_os_str() == "-")
            .count();
        if count > 1 {
            return Err("标准输入只能读取一次".into());
        }
        if out.output.as_deref().is_some_and(|p| p.as_os_str() == "-") {
            out.output = None;
        }
        Ok(out)
    }

    pub fn at_most_one(&self) -> Result<Option<&std::path::Path>> {
        if self.paths.len() > 1 {
            return Err(format!("{} 只接受一个输入", self.op));
        }
        Ok(self.paths.first().map(|v| v.as_path()))
    }

    pub fn check_options(&self, input: &Value) -> Result<()> {
        for k in input.as_object().ok_or("测量参数应为 JSON 对象")?.keys() {
            let key = k.as_str();
            let common = MEASUREMENT.contains(&key) || matches!(key, "levels" | "shipments");
            let allowed = match self.op.as_str() {
                "generate" => common || self.verify && FEEDBACK.contains(&key),
                "microbenchmark" => FIXTURE.contains(&key),
                "benchmark" => common || ARRAY.contains(&key),
                "coverage" => {
                    common
                        || MATRIX.contains(&key)
                        || matches!(
                            key,
                            "power"
                                | "optimize"
                                | "constraints"
                                | "design"
                                | "floor"
                                | "allocation"
                                | "discharge"
                                | "checkpoint"
                        )
                }
                _ => common,
            };
            if !allowed {
                return Err(format!("未知测量参数 {key}"));
            }
        }
        Ok(())
    }

    pub fn apply(&self, config: &mut Value) -> Result<()> {
        let fields = config.as_object_mut().ok_or("输入应为 JSON 对象")?;
        if self.config.get("per_min").is_some() {
            fields.remove("spm");
        }
        if self.config.get("spm").is_some() {
            fields.remove("per_min");
        }
        if self.config.get("objective").is_some() && self.op == "generate" {
            fields.remove("optimize");
        }
        if self.config.get("seed").is_some() {
            if let Some(floor) = fields.get_mut("floor").and_then(Value::as_object_mut) {
                floor.remove("seed");
            }
        }
        for (k, v) in self.config.as_object().unwrap() {
            if k == "switches" {
                let constraints = fields.entry("constraints").or_insert(json!({}));
                constraints
                    .as_object_mut()
                    .ok_or("constraints 必须为对象")?
                    .insert(k.to_owned(), v.clone());
            } else {
                fields.insert(k.to_owned(), v.clone());
            }
        }
        Ok(())
    }
}

pub fn measurement_options(input: &Value) -> Value {
    let mut out = json!({});
    for k in MEASUREMENT {
        if let Some(v) = input.get(k) {
            out[k] = v.clone();
        }
    }
    out
}
