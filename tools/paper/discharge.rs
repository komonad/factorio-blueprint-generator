//! Match two stacks by upstream crossing times within each run. The right
//! column uses the full one-second count, not a rate fitted to the excerpt.
use super::{english, label, line, rect, DiagramSvg, BLUE, GRID, INK, RUST, SUB, TEAL, WHITE};
use std::{collections::BTreeMap, fmt::Write, fs, path::Path};

#[derive(Clone, Copy)]
struct Event {
    outlet: u64,
    after: u64,
    upstream: [u64; 2],
}

fn observations(csv: &str, layout: &str) -> BTreeMap<i32, Event> {
    let mut result = BTreeMap::new();
    for row in csv.lines().skip(1) {
        let fields: Vec<_> = row.split(',').collect();
        if fields[0] != layout {
            continue;
        }
        let value = |index: usize| fields[index].parse::<u64>().unwrap();
        let event = Event {
            outlet: value(10),
            after: value(9),
            upstream: [value(11), value(12)],
        };
        assert!(result.insert(fields[1].parse().unwrap(), event).is_none());
    }
    result
}

fn dot(svg: &mut String, x: f64, y: f64, r: f64, fill: &str) {
    write!(svg, r#"<circle cx="{x}" cy="{y}" r="{r}" fill="{fill}"/>"#).unwrap();
}

fn red_packs(totals: &str, layout: &str, second: u32) -> u32 {
    let row = totals
        .lines()
        .skip(1)
        .map(|r| r.split(',').collect::<Vec<_>>())
        .find(|r| r[0] == layout && r[1] == "single" && r[5] == "automation-science-pack")
        .unwrap();
    let get = |i: usize| row[i].parse::<u32>().unwrap();
    assert!(second > 0 && second <= get(7));
    let deficits = row[13]
        .split_whitespace()
        .map(|s| s.parse::<u32>().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        get(7) * get(11) - (get(11) - get(10)) * deficits.len() as u32,
        get(9)
    );
    if deficits.contains(&second) {
        get(10)
    } else {
        get(11)
    }
}

pub(super) fn figure(root: &Path, data: &str, en: bool) -> String {
    let totals = fs::read_to_string(root.join("paper-duo.csv")).unwrap();
    let mut f = DiagramSvg::sized(530, 125, "红瓶出口的到达时刻与第六秒总量");
    let s = &mut f.svg;
    let x = |t: i32| 116. + (t - 296) as f64 * 34.8;
    // The first five ticks of second six are visible after tick 300.
    rect(
        s,
        [x(300) + 17.4, 1., 174., 122.],
        "#eef3f6",
        "none",
        0.,
        0.,
    );
    for t in 296..=305 {
        let at = x(t);
        line(s, &format!("M{at} 23V121"), GRID, 1.1);
        label(s, [at, 10.], &t.to_string(), 15., SUB, "middle");
    }
    label(s, [2., 10.], "出口 D（刻）", 15.5, SUB, "start");
    line(s, "M456 0V122", GRID, 1.2);
    label(s, [493., 10.], "第 6 秒", 15.5, SUB, "middle");
    for (layout, name, y, color) in [
        ("D00", "D00  直接落料", 57., RUST),
        ("D10", "D10  支带侧入", 108., TEAL),
    ] {
        let obs = observations(data, layout);
        label(s, [2., y], name, 15.5, INK, "start");
        line(s, &format!("M108 {y}H446"), "#94a8b5", 1.2);
        let mut pair = Vec::new();
        for t in 296..=305 {
            let id = obs[&t].outlet;
            if id == 0 {
                continue;
            }
            let at = x(t);
            if let Some(n) = [231, 233]
                .iter()
                .position(|stamp| obs[stamp].upstream.contains(&id))
            {
                assert_eq!(pair.len(), n);
                pair.push(t);
                dot(s, at, y, 11., BLUE);
                label(
                    s,
                    [at, y - 0.4],
                    &(n + 1).to_string(),
                    15.5,
                    WHITE,
                    "middle",
                );
            } else if layout == "D10" && obs.values().any(|e| e.after == id) {
                write!(
                    s,
                    r#"<path d="M{at} {y}m0 -8l8 8-8 8-8-8Z" fill="{TEAL}"/>"#
                )
                .unwrap();
            } else {
                dot(s, at, y, 6.1, BLUE);
            }
        }
        let [a, b] = pair[..] else {
            panic!("missing stack in {layout}")
        };
        let (left, right) = (x(a), x(b));
        let center = (left + right) / 2.;
        let h = y - 24.;
        line(s, &format!("M{left} {}V{h}H{right}v8", h + 8.), color, 1.8);
        rect(s, [center - 24., h - 10., 48., 20.], WHITE, "none", 0., 2.);
        let duration = format!("{} {}", b - a, if en { "ticks" } else { "刻" });
        label(s, [center, h - 0.5], &duration, 15., color, "middle");
        label(
            s,
            [493., y],
            &red_packs(&totals, layout, 6).to_string(),
            17.,
            color,
            "middle",
        );
    }
    if en {
        english(f.finish())
            .replace(
                ">红瓶出口的到达时刻与第六秒总量<",
                ">Red pack arrivals and totals in the sixth second<",
            )
            .replace(">出口 D（刻）<", ">Outlet D (tick)<")
            .replace(">第 6 秒<", ">Second 6<")
            .replace(">D00  直接落料<", ">D00  Direct<")
            .replace(">D10  支带侧入<", ">D10  Spur<")
    } else {
        f.finish()
    }
}
