//! Rebuild the complete native recipe matrix from per-case measurements.
//! Only recipe and surface identifiers from the catalog become paths.
use super::*;
use crate::validation::{checks, near};
use std::collections::BTreeMap;
use std::fmt::Write;

type Matrix = BTreeMap<(String, String, u64), Map<(f64, f64)>>;

fn read(file: &Path) -> Result<Value> {
    let bytes = fs::read(file).map_err(|e| format!("{} · {e}", file.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{} · {e}", file.display()))
}

// Ten significant digits keep the minimum column compatible with the
// published table, including integer counts on the solid outputs.
fn minimum(q: f64) -> String {
    if q == 0. {
        return "0".to_owned();
    }
    let scientific = format!("{q:.9e}");
    let (m, e) = scientific.split_once('e').unwrap();
    let exp = e.parse::<i32>().unwrap();
    let trim = |s: &str| s.trim_end_matches('0').trim_end_matches('.').to_owned();
    if !(-4..10).contains(&exp) {
        format!("{}e{exp:+03}", trim(m))
    } else if exp == 9 {
        format!("{q:.0}")
    } else {
        trim(&format!("{q:.places$}", places = (9 - exp) as usize))
    }
}

fn render(matrix: Matrix, sites: &[String]) -> String {
    let mut csv = "recipe,product,target_s".to_owned();
    for s in sites {
        write!(csv, ",{s}_mean_s,{s}_minimum").unwrap();
    }
    csv.push('\n');
    for ((name, item, bits), measured) in matrix {
        write!(csv, "{name},{item},{:?}", f64::from_bits(bits)).unwrap();
        for s in sites {
            if let Some(&(mean, low)) = measured.get(s) {
                write!(csv, ",{mean:.5},{}", minimum(low)).unwrap();
            } else {
                csv.push_str(",,");
            }
        }
        csv.push('\n');
    }
    csv
}

fn collect(matrix: &mut Matrix, root: &Path, index: &Value, e: &Example) -> Result<bool> {
    let row = &index["recipes"][&e.key];
    let site = &e.site;
    let name = &e.name;
    let folder = format!("{site}/{name}");
    let dir = root.join(&folder);
    let job = read(&dir.join("job.json"))?;
    let layout = read(&dir.join("layout.json"))?;
    let report = read(&dir.join("measurement.json"))?;
    let options = &row["options"];
    let window = integer(&index["warmup_by_surface"][site])?;
    let expected = json!(e.rates);
    let summary = review(std::slice::from_ref(&layout), &report, options)?;
    let passed = summary["passed"] == true;
    if row["directory"] != folder
        || row["surface"] != *site
        || row["recipe"] != *name
        || !equivalent(&job, &e.config)
        || layout["surface"] != *site
        || layout["id"] != e.key
        || rows(&layout["processes"])?.len() != 1
        || layout["processes"][0]["recipe"] != *name
        || !equivalent(&layout["outputs_s"], &expected)
        || !equivalent(&row["targets_s"], &expected)
        || row["blueprint_sha256"] != summary["cases"][0]["blueprint_sha256"]
        || options["native"] != true
        || summary["seconds"] != index["seconds"]
        || summary["warmup"] != window
        || row["warmup"] != window
        || summary["copies"] != 1
        || summary["strict"] != index["strict"]
        || summary["strict_passed"] != row["strict_passed"]
        || row["status"] != if passed { "passed" } else { "shortfall" }
    {
        return Err("任务、蓝图、采样条件或汇总不一致".into());
    }
    let outputs = rows(&report["cases"][0]["outputs"])?;
    if outputs.len() != e.rates.len()
        || row["outlets"]
            .as_object()
            .is_none_or(|m| m.len() != outputs.len())
    {
        return Err("单步产物数量不符".into());
    }
    for out in outputs {
        let k = text(&out["name"])?;
        let rate = *e.rates.get(k).ok_or("出现未声明的单步产物")?;
        let recorded = &row["outlets"][k];
        let mean = num(&out["rate"])?;
        let low = num(&out["minimum"])?;
        let liquid = data().is_fluid(k);
        let lanes = checks::values(&out["lanes"], false)?;
        let series = checks::values(&out["series"], liquid)?;
        if !near(num(&out["target"])?, rate)
            || !near(num(&recorded["mean_s"])?, mean)
            || recorded["minimum"] != out["minimum"]
            || recorded["maximum"] != out["maximum"]
            || recorded["strict_failures"] != out["strict_failures"]
        {
            return Err(format!("出口摘要错误 · {k}"));
        }
        if checks::failures(k, rate, &series[window as usize..], Some(&lanes), false)? != 0 {
            return Err(format!("平均交付不足 · {k}"));
        }
        let key = (name.clone(), k.to_owned(), rate.to_bits());
        if matrix
            .entry(key)
            .or_default()
            .insert(site.clone(), (mean, low))
            .is_some()
        {
            return Err(format!("单步产物重复 · {k}"));
        }
    }
    Ok(passed)
}

/// Export a complete `coverage` checkpoint covering all sites. The table
/// includes a minimum and a mean for each outlet with sufficient mean delivery.
pub fn coverage_csv(root: &Path) -> Result<String> {
    let index = read(&root.join("coverage.json"))?;
    let jobs = index["recipes"]
        .as_object()
        .filter(|m| !m.is_empty())
        .ok_or("测量索引缺失")?;
    let options = &jobs.values().next().unwrap()["options"];
    let selection = Selection {
        surface: Some("all".into()),
        attempts: Some(integer(&index["attempts"])? as usize),
        ..Default::default()
    };
    let expected = examples(&selection, options)?;
    let n = expected.len();
    if index["complete"] != true
        || index["total"] != n
        || index["completed"] != n
        || jobs.len() != n
        || index["game"] != data().version
        || index["native"] != true
        || index["offline"] != false
        || index["control_sha256"] != digest(CONTROL.as_bytes())
    {
        return Err("需要完整的全地表原生单步实测".into());
    }
    let mut matrix = Matrix::new();
    let mut counts = Map::<usize>::new();
    for example in expected {
        let ok = collect(&mut matrix, root, &index, &example)
            .map_err(|e| format!("{} · {e}", example.key))?;
        *counts
            .entry(if ok { "passed" } else { "shortfall" }.into())
            .or_default() += 1;
    }
    if index["counts"] != json!(counts) || index["passed"] != (counts.get("passed") == Some(&n)) {
        return Err("验收汇总与逐图记录不一致".into());
    }
    Ok(render(matrix, &data().site_order))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_surface_cells_are_empty_and_rates_keep_their_precision() {
        let mut rows = Matrix::new();
        rows.entry(("steam".into(), "steam".into(), 5000f64.to_bits()))
            .or_default()
            .insert("vulcanus".into(), (11111.111111, 5678.12345678));
        let csv = render(rows, &["nauvis".into(), "vulcanus".into()]);
        assert_eq!(csv,"recipe,product,target_s,nauvis_mean_s,nauvis_minimum,vulcanus_mean_s,vulcanus_minimum\nsteam,steam,5000.0,,,11111.11111,5678.123457\n");
        assert_eq!(minimum(0.), "0");
        assert_eq!(minimum(42.), "42");
        assert_eq!(minimum(1e-5), "1e-05");
    }
}
