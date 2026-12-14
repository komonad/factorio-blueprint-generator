use super::{name, num, rows};
use crate::plan::Answer;
use serde_json::{json, Value};
use std::collections::BTreeMap;
// Each process contributes one observation to a complete paired block.
// The binomial sign interval for the median is two-sided and Bonferroni
// adjusted across all unordered layout pairs.
pub(super) fn contrast(a: &[f64], b: &[f64], family: usize) -> Answer<Value> {
    let n = a.len();
    if n == 0 || n != b.len() || a.iter().chain(b).any(|v| !v.is_finite() || *v <= 0.) {
        return Err("配对计时区组长度或数值无效".into());
    }
    let mut seq = a
        .iter()
        .zip(b)
        .map(|(x, y)| x.ln() - y.ln())
        .collect::<Vec<_>>();
    seq.sort_by(f64::total_cmp);
    let pct = |x: f64| 100. * x.exp_m1();
    let median = (seq[(n - 1) / 2] + seq[n / 2]) / 2.;
    let mut log_probability = -(n as f64) * std::f64::consts::LN_2;
    let mut tail = 0.;
    let mut ci = Value::Null;
    let mut verdict = "inconclusive";
    for i in 0..n.div_ceil(2) {
        tail += log_probability.exp();
        if 2. * tail * family as f64 > 0.05 {
            break;
        }
        let (low, high) = (seq[i], seq[n - i - 1]);
        ci = json!({"low_pct":pct(low),"high_pct":pct(high),"confidence":1.-2.*tail});
        verdict = if high < 0. {
            "faster"
        } else if low > 0. {
            "slower"
        } else {
            "inconclusive"
        };
        log_probability += ((n - i) as f64 / (i + 1) as f64).ln();
    }
    Ok(
        json!({"rounds":n,"delta_pct":pct(median),"interval":ci,"verdict":verdict,
        "wins":seq.iter().filter(|&&x|x<0.).count(),"losses":seq.iter().filter(|&&x|x>0.).count()}),
    )
}

pub(super) fn paired(candidates: &[Value], eligible: &[usize]) -> Answer<Value> {
    if candidates[0]["array"].is_null() {
        return Ok(Value::Null);
    }
    let family = eligible.len() * (eligible.len() - 1) / 2;
    let mut table = json!({});
    let mut series = BTreeMap::new();
    for &i in eligible {
        let row = &candidates[i];
        let block_means = rows(&row["array"]["means_us"])?
            .iter()
            .map(num)
            .collect::<Answer<Vec<_>>>()?;
        series.insert(name(&row["name"])?, block_means);
    }
    for (&a, x) in &series {
        for (&b, y) in &series {
            if a != b {
                table[a][b] = contrast(x, y, family)?;
            }
        }
    }
    Ok(
        json!({"family":family,"comparisons":table,"rounds":series.values().next().map(Vec::len),
        "statistic":"median paired log ratio","unit":"complete block",
        "confidence":0.95,"correction":"Bonferroni","noise_source":"between-block variation",
        "identical_save_controls":false}),
    )
}
