//! The two belt paths share their station coordinates. The lower plot uses
//! the same tick scale for both runs and follows stack IDs from the inlet.
use super::{label, line, rect, DiagramSvg, BLUE, GRID, INK, RUST, SUB, TEAL, WHITE};
use fbg_core::exchange;
use std::{collections::BTreeMap, fmt::Write};
use std::{fs, path::Path};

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

fn panel(figure: &mut DiagramSvg, index: usize, root: &Path, en: bool) {
    let layout = ["D00", "D10"][index];
    let designs = fs::read_to_string(root.join("paper-duo-designs.csv")).unwrap();
    let encoded = designs
        .lines()
        .find(|row| row.starts_with(layout))
        .unwrap()
        .split(',')
        .nth(14)
        .unwrap();
    let bp = exchange::decode(encoded).unwrap();
    let positions = fs::read_to_string(root.join("paper-discharge.csv")).unwrap();
    let stats = positions
        .lines()
        .find(|row| row.starts_with(&format!("{layout},automation-science-pack,")))
        .unwrap();
    // The trailing scalar fields follow a quoted JSON histogram containing commas.
    let coord = |field: &str| {
        let i = positions
            .lines()
            .next()
            .unwrap()
            .rsplit(',')
            .position(|v| v == field)
            .unwrap();
        stats.rsplit(',').nth(i).unwrap().parse::<f64>().unwrap()
    };
    let (x, y) = (coord("arm_x"), coord("arm_y"));
    let entities = bp["blueprint"]["entities"].as_array().unwrap();
    for (dx, dy, name) in [
        (-3., 0., "stack-inserter"),
        (0., 0., "stack-inserter"),
        (6., 0., "ee-infinity-loader"),
    ] {
        assert!(
            entities.iter().any(|v| v["position"]["x"] == x + dx
                && v["position"]["y"] == y + dy
                && v["name"] == name),
            "{layout}: invalid station coordinates"
        );
    }
    let (x0, y0) = (x - 4.5, y - 3.5);
    let left = 22. + index as f64 * 605.;
    let title = match (en, index) {
        (false, 0) => "(a)   D00    直接落料",
        (false, _) => "(b)   D10    短支带侧入",
        (true, 0) => "(a)   D00    Direct discharge",
        (true, _) => "(b)   D10    Side belt",
    };
    label(&mut figure.svg, [left, 22.], title, 28., INK, "start");
    figure.panel(&bp, [left, 57.], 50., [x0, y0, 11., 5.]);
    for (n, key) in [(1.5, "A"), (4.5, "B"), (5.5, "C"), (9.5, "D")] {
        let x = left + n * 50.;
        let (y, dir) = if key == "D" { (210., -1.) } else { (307., 1.) };
        line(
            &mut figure.svg,
            &format!("M{x} {y}v{}", dir * 12.),
            SUB,
            1.6,
        );
        label(&mut figure.svg, [x, y + dir * 29.], key, 24., INK, "middle");
    }
}
fn timeline(svg: &mut String, data: &str, en: bool) {
    label(
        svg,
        [16., 296.],
        if en {
            "(c)   Arrivals at the outlet (D)"
        } else {
            "(c)   出口 D 的到达时刻"
        },
        28.,
        INK,
        "start",
    );
    label(
        svg,
        [1182., 296.],
        if en {
            "One dot per stack of four packs"
        } else {
            "每个圆点代表一堆红瓶（4 件）"
        },
        22.,
        SUB,
        "end",
    );
    let x = |i: i32| 210. + i as f64 * 71.;
    for j in 0..14 {
        let at = x(j);
        line(svg, &format!("M{at} 364V536"), GRID, 1.6);
        label(svg, [at, 340.], &(292 + j).to_string(), 22., SUB, "middle");
    }
    label(
        svg,
        [18., 340.],
        if en { "Game tick" } else { "游戏刻" },
        22.,
        SUB,
        "start",
    );
    for (n, k) in ["D00", "D10"].iter().enumerate() {
        let obs = observations(data, k);
        let next = |tick| obs[&tick].outlet;
        let y = 420. + 102. * n as f64;
        let labelname = match (en, n) {
            (true, 0) => "D00  Direct",
            (true, _) => "D10  Side belt",
            (false, 0) => "D00  直接落料",
            (false, _) => "D10  支带侧入",
        };
        label(svg, [18., y], labelname, 22., INK, "start");
        line(svg, &format!("M193 {y}H1150"), "#91a5b9", 1.4);
        let mut tracked = Vec::new();
        for j in 0..14 {
            let t = 292 + j;
            let id = next(t);
            if id == 0 {
                continue;
            }
            let source = if obs[&231].upstream.contains(&id) {
                Some("1")
            } else if obs[&233].upstream.contains(&id) {
                Some("2")
            } else {
                None
            };
            let branch = n == 1 && obs.values().any(|e| e.after == id);
            if let Some(number) = source {
                tracked.push(j);
                dot(svg, x(j), y, 16., BLUE);
                label(svg, [x(j), y - 0.5], number, 21., WHITE, "middle");
            } else {
                dot(svg, x(j), y, 9.5, if branch { TEAL } else { BLUE });
            }
        }
        assert_eq!(tracked.len(), 2);
        let (a, b) = (tracked[0], tracked[1]);
        let (x1, x2) = (x(a), x(b));
        let color = if n == 0 { RUST } else { TEAL };
        let h = y - 31.;
        line(
            svg,
            &format!("M{x1} {}V{h}H{x2}V{}", h + 7., h + 7.),
            color,
            2.5,
        );
        let duration = (b - a).to_string() + if en { " ticks" } else { " 刻" };
        rect(
            svg,
            [(x1 + x2) / 2. - 41., h - 16., 82., 32.],
            WHITE,
            "none",
            0.,
            0.,
        );
        label(
            svg,
            [(x1 + x2) / 2., h - 1.],
            &duration,
            23.,
            color,
            "middle",
        );
    }
}
pub(super) fn figure(root: &Path, data: &str, en: bool) -> String {
    let family = if en {
        "Arial, Liberation Sans, Noto Sans, sans-serif"
    } else {
        "Microsoft YaHei, Noto Sans CJK SC, Source Han Sans SC, PingFang SC, SimHei, Noto Sans SC"
    };
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="660" viewBox="0 0 1200 660" font-family="{family}"><rect width="1200" height="660" fill="white"/>"#
    );
    let mut f = DiagramSvg { svg, panels: 0 };
    for i in 0..2 {
        panel(&mut f, i, root, en);
    }
    if en {
        f.svg = f.svg.replace(">红瓶<", ">Red packs<");
    }
    f.svg.push_str(r#"<g transform="translate(0 110)">"#);
    line(&mut f.svg, "M16 262H1184", GRID, 1.5);
    timeline(&mut f.svg, data, en);
    f.svg.push_str("</g>");
    f.finish()
}
