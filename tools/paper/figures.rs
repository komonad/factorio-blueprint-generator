//! Rebuild the layout diagrams from the exchange strings used in the experiments.
mod discharge;
mod standalone;
use fbg_core::{exchange, geometry};
use serde_json::Value;
use std::{fmt::Write, fs, path::Path};

fn main() {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if !args.is_empty() {
        if let Err(err) = standalone::run(&args) {
            eprintln!("{err}");
            std::process::exit(1);
        }
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/figures");
    let trace = fs::read_to_string(root.join("paper-discharge-example.csv")).unwrap();
    for en in [false, true] {
        let suffix = if en { "-en" } else { "" };
        fs::write(
            root.join(format!("paper-discharge{suffix}.svg")),
            discharge::figure(&root, &trace, en),
        )
        .unwrap();
    }
    for (file, name, draw) in diagrams() {
        let raw = fs::read_to_string(root.join(format!("{file}.txt"))).unwrap();
        let data = exchange::decode(&raw).unwrap();
        let picture = draw(&data);
        fs::write(root.join(format!("paper-{name}.svg")), &picture).unwrap();
        fs::write(root.join(format!("paper-{name}-en.svg")), english(picture)).unwrap();
    }
}

type Diagram = (&'static str, &'static str, fn(&Value) -> String);

fn diagrams() -> [Diagram; 3] {
    [
        ("mixed-supply", "cable", cable),
        ("cryogenic-14400", "heating", heating),
        ("compact", "compact", compact),
    ]
}

const INK: &str = "#173147";
const SUB: &str = "#405766";
const BLUE: &str = "#244d78";
const TEAL: &str = "#007667";
const RUST: &str = "#a23c13";
const GRID: &str = "#d4dfe2";
const GREEN: &str = "#bee8d7";
const PEACH: &str = "#f8c795";
const VIOLET: &str = "#d1c3eb";
const STEEL: &str = "#b1c5da";
const SKY: &str = "#238bb8";
const ORANGE: &str = "#de671a";
const WHITE: &str = "#ffffff";

struct DiagramSvg {
    svg: String,
    panels: usize,
}

fn rect(svg: &mut String, bounds: [f64; 4], fill: &str, stroke: &str, sw: f64, r: f64) {
    let [x, y, w, h] = bounds;
    write!(svg,r#"<rect x="{x:.2}" y="{y:.2}" width="{w:.2}" height="{h:.2}" rx="{r:.2}" fill="{fill}" stroke="{stroke}" stroke-width="{sw:.2}"/>"#).unwrap();
}

fn label(svg: &mut String, at: [f64; 2], txt: &str, size: f64, color: &str, anchor: &str) {
    let [x, y] = at;
    let y = y + 0.35 * size;
    let txt = txt
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    write!(svg,r#"<text x="{x:.2}" y="{y:.2}" font-size="{size:.2}" text-anchor="{anchor}" fill="{color}">{txt}</text>"#).unwrap();
}

fn line(svg: &mut String, d: &str, col: &str, w: f64) {
    write!(svg,r#"<path d="{d}" fill="none" stroke="{col}" stroke-width="{w:.2}" stroke-linecap="round" stroke-linejoin="round"/>"#).unwrap();
}

fn box_color(e: &Value) -> (&'static str, &'static str, &'static str) {
    let name = e["name"].as_str().unwrap();
    let rec = e["recipe"].as_str().unwrap_or("");
    match name {
        "foundry" => (
            PEACH,
            "#965329",
            match rec {
                "casting-low-density-structure" => "轻质框架",
                "casting-copper-cable" => "铸铜缆",
                "casting-iron" => "铸铁板",
                _ => "",
            },
        ),
        "electromagnetic-plant" => (
            GREEN,
            TEAL,
            match rec {
                "copper-cable" => "铜缆",
                "superconductor" => "A",
                "quantum-processor" => "D",
                _ => "绿板",
            },
        ),
        "biochamber" if rec == "carbon-fiber" => ("#e2efcd", "#4e7528", "B"),
        "assembling-machine-3" if rec == "tungsten-carbide" => (PEACH, RUST, "C"),
        "assembling-machine-3" => (
            GREEN,
            TEAL,
            match rec {
                "iron-chest" => "铁箱",
                "chemical-science-pack" => "蓝瓶",
                "automation-science-pack" => "红瓶",
                "engine-unit" => "内燃机",
                _ => "",
            },
        ),
        "cryogenic-plant" => (
            GREEN,
            TEAL,
            if rec == "fluoroketone-cooling" {
                "氟酮冷却"
            } else {
                "低温科技包"
            },
        ),
        "chemical-plant" | "oil-refinery" => (VIOLET, "#705a97", ""),
        "electric-furnace" => (PEACH, "#965329", "电炉"),
        "beacon" => ("#d6e0ed", "#7188a4", "塔"),
        "substation" | "roboport" | "lightning-rod" | "ee-infinity-accumulator-primary-output" => {
            ("#f1f3f6", "#8898a6", "")
        }
        "heating-tower" => ("#ffa567", RUST, "供热"),
        "decider-combinator" | "arithmetic-combinator" => (VIOLET, "#614296", ""),
        "ee-infinity-loader" | "ee-infinity-pipe" => (INK, INK, ""),
        _ if name.ends_with("inserter") => ("#f4ae82", "#913809", ""),
        _ if name.ends_with("splitter") => ("#a7bfd9", BLUE, ""),
        _ => ("#c0cfdf", "#7d92a9", ""),
    }
}

fn draw_machine(s: &mut String, e: &Value, x: f64, y: f64, t: f64, visible: bool, plate: bool) {
    let name = e["name"].as_str().unwrap();
    let d = e["direction"].as_i64().unwrap_or_default() as i32;
    if name.contains("belt")
        || name == "pipe"
        || name == "heat-pipe"
        || name == "pipe-to-ground"
        || name.ends_with("valve")
    {
        return;
    }
    let (w, h) = geometry::footprint(name, dir(e));
    let (w, h) = (w as f64, h as f64);
    let (fill, stroke, txt) = box_color(e);
    let txt = if plate { standalone::caption(e) } else { txt };
    let full = t >= 12.;
    let pad = if full { 1.1 } else { 0.25 };
    let sw = if full { 1.65 } else { 0.65 };
    let bounds = [
        x - w * t / 2. + pad,
        y - h * t / 2. + pad,
        w * t - 2. * pad,
        h * t - 2. * pad,
    ];
    rect(
        s,
        bounds,
        fill,
        stroke,
        sw,
        if full { t * 0.10 } else { 0.35 },
    );
    if !full {
        return;
    }
    if name.ends_with("inserter") || name == "ee-infinity-loader" {
        let angle = (if name.ends_with("inserter") { 180 } else { 0 }) + d / 4 * 90;
        let mark = if name.ends_with("inserter") {
            "#6d2c0b"
        } else {
            WHITE
        };
        write!(
            s,
            r#"<g transform="translate({x:.1} {y:.1}) rotate({angle}) scale({t:.2})">"#
        )
        .unwrap();
        line(s, "M-.17 -.04L0 -.22 .17 -.04 M0 -.21V.23", mark, 0.085);
        s.push_str("</g>");
    } else if name == "ee-infinity-pipe" {
        rect(
            s,
            [x - t * 0.2, y - t * 0.2, t * 0.4, t * 0.4],
            "#91e6ff",
            "none",
            0.,
            t * 0.15,
        );
    } else if visible && !txt.is_empty() {
        let tower = name == "beacon";
        let font = if plate {
            let n = txt.chars().count() as f64;
            (t * (w - 0.42) / n).min(if tower { t * 0.50 } else { t * 0.68 })
        } else if tower {
            18.
        } else {
            (t * (w - 0.34) / txt.chars().count() as f64).min(24.)
        };
        label(
            s,
            [x, y],
            txt,
            font,
            if tower { "#526b84" } else { INK },
            "middle",
        );
    }
}

type Pos = (i32, i32);
type Map<'a> = std::collections::BTreeMap<Pos, &'a Value>;

fn forward((x, y): Pos, d: u8) -> Pos {
    let (u, v) = match d % 4 {
        0 => (0, -1),
        1 => (1, 0),
        2 => (0, 1),
        _ => (-1, 0),
    };
    (x + u, y + v)
}

fn dir(e: &Value) -> u8 {
    e["direction"].as_u64().unwrap_or(0) as u8 / 4
}
fn pos(e: &Value) -> Pos {
    (
        e["position"]["x"].as_f64().unwrap().floor() as i32,
        e["position"]["y"].as_f64().unwrap().floor() as i32,
    )
}
fn joins(e: &Value, side: u8, heat: bool) -> bool {
    match e["name"].as_str().unwrap() {
        "heat-pipe" => heat,
        "pipe-to-ground" => !heat && dir(e) == side,
        "pipe" | "ee-infinity-pipe" => !heat,
        k if k.ends_with("valve") => !heat && dir(e) % 2 == side % 2,
        _ => false,
    }
}

#[derive(Default)]
struct Tracks {
    belt: String,
    arrows: String,
    underground: String,
    hatch: String,
    heat: String,
    pipe: String,
    buried: String,
    caps: String,
    ports: String,
    sockets: Vec<(f64, f64, u8)>,
}
fn coord(p: Pos) -> (f64, f64) {
    (p.0 as f64 + 0.5, p.1 as f64 + 0.5)
}
fn vec2(d: u8) -> (f64, f64) {
    let (dx, dy) = forward((0, 0), d);
    (dx as f64, dy as f64)
}

impl Tracks {
    fn belt(&mut self, at: Pos, e: &Value, grid: &Map) {
        let (x, y) = coord(at);
        let d = dir(e);
        let (dx, dy) = vec2(d);
        let end = e["type"].as_str();
        let mut sides = Vec::new();
        if end != Some("output") {
            for i in 0..4 {
                let Some(&adj) = grid.get(&forward(at, i)) else {
                    continue;
                };
                if i == d || dir(adj) != (i + 2) % 4 || adj["type"] == "input" {
                    continue;
                }
                let k = adj["name"].as_str().unwrap();
                if k.ends_with("-belt") || k.ends_with("splitter") || k == "ee-infinity-loader" {
                    sides.push(i)
                }
            }
        }
        if sides.is_empty() {
            sides.push((d + 2) % 4)
        }
        let mut tip = (x, y, dx, dy);
        let lead = if end == Some("output") { 0.35 } else { 0.5 };
        let run = if end == Some("input") { 0.35 } else { 0.5 };
        let path = if end.is_some() {
            &mut self.underground
        } else {
            &mut self.belt
        };
        for &i in &sides {
            let (u, v) = vec2(i);
            let a = x + lead * u;
            let b = y + lead * v;
            let ex = x + run * dx;
            let ey = y + run * dy;
            let bend = sides.len() == 1 && end.is_none() && u * dx + v * dy == 0.;
            write!(path, "M{a} {b}").unwrap();
            if bend {
                write!(path, "Q{x} {y} {ex} {ey}").unwrap();
                let q = std::f64::consts::FRAC_1_SQRT_2;
                tip = (
                    x + 0.125 * (u + dx),
                    y + 0.125 * (v + dy),
                    (dx - u) * q,
                    (dy - v) * q,
                );
            } else {
                write!(path, "L{x} {y} {ex} {ey}").unwrap();
            }
        }
        if let Some(k) = end {
            let sign = if k == "input" { 1. } else { -1. };
            let (a, b) = (x + 0.30 * sign * dx, y + 0.30 * sign * dy);
            write!(
                self.hatch,
                "M{} {}L{} {}",
                a + dy * 0.32,
                b - dx * 0.32,
                a - dy * 0.32,
                b + dx * 0.32
            )
            .unwrap();
        }
        let (a, b, u, v) = tip;
        write!(
            self.arrows,
            "M{:.3} {:.3}l{:.3} {:.3} {:.3} {:.3}",
            a - 0.1 * u - 0.18 * v,
            b - 0.1 * v + 0.18 * u,
            0.2 * u + 0.18 * v,
            0.2 * v - 0.18 * u,
            -0.2 * u + 0.18 * v,
            -0.2 * v - 0.18 * u
        )
        .unwrap();
    }
    fn tube(&mut self, at: Pos, e: &Value, grid: &Map) {
        let heat = e["name"] == "heat-pipe";
        let path = if heat { &mut self.heat } else { &mut self.pipe };
        let (x, y) = coord(at);
        for d in [1, 2] {
            let p = forward(at, d);
            if joins(e, d, heat)
                && grid
                    .get(&p)
                    .is_some_and(|next| joins(next, (d + 2) % 4, heat))
            {
                let (u, v) = coord(p);
                write!(path, "M{x} {y}L{u} {v}").unwrap();
            }
        }
        if e["name"] == "pipe-to-ground" {
            let d = (dir(e) + 2) % 4;
            if d == 1 || d == 2 {
                let mut q = at;
                for _ in 1..=11 {
                    q = forward(q, d);
                    if let Some(&z) = grid.get(&q) {
                        if z["name"] == "pipe-to-ground" && dir(z) == d {
                            let (u, v) = coord(q);
                            write!(self.buried, "M{x} {y}L{u} {v}").unwrap();
                            break;
                        }
                    }
                }
            }
            let (dx, dy) = vec2(dir(e));
            write!(
                self.caps,
                "M{} {}L{} {}",
                x - 0.27 * dy,
                y + 0.27 * dx,
                x + 0.27 * dy,
                y - 0.27 * dx
            )
            .unwrap();
        }
    }
    fn connect(&mut self, ext: Pos, d: u8, grid: &Map, heat: bool, inlet: bool) {
        if !grid.get(&ext).is_some_and(|p| joins(p, (d + 2) % 4, heat)) {
            return;
        }
        let (dx, dy) = vec2(d);
        let (x, y) = coord(ext);
        let path = if heat { &mut self.heat } else { &mut self.pipe };
        let (a, b) = (x - 0.52 * dx, y - 0.52 * dy);
        write!(path, "M{x} {y}L{a} {b}").unwrap();
        if !heat {
            self.sockets
                .push((a, b, if inlet { (d + 2) % 4 } else { d }));
        }
    }
    fn build(ents: &[Value], bounds: [f64; 4]) -> Self {
        let [x0, y0, w, h] = bounds;
        let mut tracks = Self::default();
        let mut grid = Map::new();
        for e in ents {
            let (i, j) = pos(e);
            let (x, y) = (i as f64, j as f64);
            if x < x0 - 11. || y < y0 - 11. || x > x0 + w + 11. || y > y0 + h + 11. {
                continue;
            }
            let k = e["name"].as_str().unwrap();
            let (nw, nh) = geometry::footprint(k, dir(e));
            for y in j - nh / 2..j - nh / 2 + nh {
                for x in i - nw / 2..i - nw / 2 + nw {
                    grid.insert((x, y), e);
                }
            }
        }
        for (&at, &e) in &grid {
            if at != pos(e) {
                continue;
            }
            let k = e["name"].as_str().unwrap();
            if k.ends_with("-belt") {
                tracks.belt(at, e, &grid)
            } else if k.contains("pipe") || k.ends_with("valve") {
                tracks.tube(at, e, &grid)
            } else if k == "heating-tower" {
                for (i, j, d) in geometry::heating_sockets() {
                    tracks.connect((at.0 + i, at.1 + j), d, &grid, true, false)
                }
            } else if let Some(recipe) = e["recipe"].as_str() {
                for socket in geometry::fluid_sockets(k, recipe, dir(e)).unwrap_or_default() {
                    let ext = (at.0 + socket.dx, at.1 + socket.dy);
                    tracks.connect(ext, socket.direction, &grid, false, socket.inlet)
                }
            }
        }
        for &(x, y, d) in &tracks.sockets {
            write!(tracks.ports,r##"<g transform="translate({x:.2} {y:.2}) rotate({})"><circle r=".29" fill="#125583" stroke="#fff" stroke-width=".04"/><path d="M-.14 .08L0 -.16 .14 .08Z" fill="white"/></g>"##,d as i32*90).unwrap();
        }
        tracks
    }

    fn render(&self, s: &mut String, tile: f64) {
        let full = tile >= 12.;
        if full && !self.buried.is_empty() {
            write!(s,r#"<path d="{}" stroke="{SKY}" stroke-width=".085" stroke-dasharray=".26 .18" stroke-linecap="round" opacity=".9" fill="none"/>"#,self.buried).unwrap();
        }
        let band = |s: &mut String, p: &str, c: &str, w: f64| {
            if !p.is_empty() {
                write!(s,r#"<path d="{p}" stroke-width="{w:.2}" stroke="{c}" fill="none" stroke-linejoin="round"/>"#).unwrap();
            }
        };
        if full {
            band(s, &self.belt, "#7d94ac", 0.83);
            band(s, &self.underground, BLUE, 0.83);
        }
        band(
            s,
            &self.belt,
            if full { "#dce7f4" } else { "#bbcde0" },
            0.74,
        );
        band(
            s,
            &self.underground,
            if full { "#a6c3dd" } else { "#809ab6" },
            0.74,
        );
        if full {
            line(s, &self.arrows, BLUE, 0.06);
            line(s, &self.hatch, INK, 0.11);
        }
        for (path, outline, color, edge, core, overview) in [
            (&self.heat, RUST, ORANGE, 0.26, 0.18, 0.36),
            (&self.pipe, "#115780", SKY, 0.46, 0.35, 0.76),
        ] {
            if path.is_empty() {
                continue;
            }
            if full {
                line(s, path, outline, edge);
            }
            line(s, path, color, if full { core } else { overview });
        }
        if full && !self.caps.is_empty() {
            line(s, &self.caps, "#145982", 0.22);
            line(s, &self.caps, "#e6f7ff", 0.09);
        }
    }
}

impl DiagramSvg {
    fn new(h: usize, title: &str) -> Self {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1060 {h}" width="1060" height="{h}" font-family="Microsoft YaHei, Noto Sans CJK SC, Source Han Sans SC, PingFang SC, SimHei, Noto Sans SC, Arial"><title>{title}</title><rect width="1060" height="{h}" fill="white"/>"#
        );
        Self { svg, panels: 0 }
    }
    fn key(&mut self, y: f64, entries: &[(&str, &str)]) {
        // Both languages share these coordinates. Leave room for the longer label.
        let step = (1036. / entries.len() as f64).min(169.);
        let mut x = (1060. - step * entries.len() as f64) / 2. + 16.;
        for (txt, col) in entries {
            if matches!(*col, SKY | ORANGE | STEEL) {
                let width = match *col {
                    SKY => 7.,
                    ORANGE => 3.5,
                    _ => 12.,
                };
                line(&mut self.svg, &format!("M{x} {y}h18"), col, width);
            } else {
                rect(&mut self.svg, [x, y - 8.5, 20., 17.], col, SUB, 1.1, 2.);
            }
            label(&mut self.svg, [x + 28., y], txt, 15.5, SUB, "start");
            x += step;
        }
    }
    fn heading(&mut self, x: f64, y: f64, tag: &str, title: &str, col: &str) {
        rect(&mut self.svg, [x, y - 15., 34., 32.], col, "none", 0., 3.);
        label(&mut self.svg, [x + 17., y], tag, 22., WHITE, "middle");
        label(&mut self.svg, [x + 47., y], title, 23., INK, "start");
    }
    fn panel(&mut self, bp: &Value, at: [f64; 2], tile: f64, bounds: [f64; 4]) {
        self.draw_panel(bp, at, tile, bounds, false);
    }
    fn draw_panel(&mut self, bp: &Value, at: [f64; 2], tile: f64, bounds: [f64; 4], plate: bool) {
        let [x0, y0, w, h] = bounds;
        let [a, b] = at;
        let panel = [a, b, w * tile, h * tile];
        let svg = &mut self.svg;
        self.panels += 1;
        let id = self.panels;
        writeln!(svg, r#"<defs><clipPath id="map-{id}">"#).unwrap();
        rect(svg, panel, WHITE, "none", 0., 0.);
        writeln!(svg, "</clipPath></defs><g clip-path=\"url(#map-{id})\">").unwrap();
        rect(svg, panel, "#fafcfe", "none", 0., 0.);
        if tile >= 12. {
            for i in (1..w as i32).filter(|i| i % 4 == 0) {
                let x = a + i as f64 * tile;
                line(svg, &format!("M{x:.1} {b:.1}v{:.1}", h * tile), GRID, 0.55);
            }
            for j in (1..h as i32).filter(|j| j % 4 == 0) {
                let y = b + j as f64 * tile;
                line(svg, &format!("M{a:.1} {y:.1}h{:.1}", w * tile), GRID, 0.55);
            }
        }
        let ents = bp["blueprint"]["entities"].as_array().unwrap();
        let tracks = Tracks::build(ents, bounds);
        let transform = format!(
            r#"<g transform="translate({a} {b}) scale({tile}) translate({} {})">"#,
            -x0, -y0
        );
        svg.push_str(&transform);
        tracks.render(svg, tile);
        svg.push_str("</g>");
        for e in ents {
            let x = e["position"]["x"].as_f64().unwrap() - x0;
            let y = e["position"]["y"].as_f64().unwrap() - y0;
            if x < -2.5 || y < -2.5 || x > w + 2.5 || y > h + 2.5 {
                continue;
            }
            let (dw, dh) = geometry::footprint(e["name"].as_str().unwrap(), dir(e));
            let visible = x.min(w - x) >= dw as f64 / 2. && y.min(h - y) >= dh as f64 / 2.;
            draw_machine(svg, e, a + x * tile, b + y * tile, tile, visible, plate);
        }
        if tile >= 12. {
            svg.push_str(&transform);
            svg.push_str(&tracks.ports);
            svg.push_str("</g>");
        }
        svg.push_str("</g>\n");
        rect(svg, panel, "none", "#8fa5b1", 1.25, 0.);
    }
    fn finish(mut self) -> String {
        self.svg.push_str("</svg>\n");
        self.svg
    }
}

fn cable(data: &Value) -> String {
    let entities = data["blueprint"]["entities"].as_array().unwrap();
    let count = |name: &str| entities.iter().filter(|e| e["name"] == name).count();
    assert_eq!(count("electromagnetic-plant"), 2);
    assert_eq!(count("foundry"), 2);
    assert_eq!(
        count("arithmetic-combinator") + count("decider-combinator"),
        2
    );
    let mut f = DiagramSvg::new(208, "祝融星上两种工艺合流生产铜缆");
    let s = &mut f.svg;
    // Each outgoing stroke represents a lane. The final pair shares a belt.
    let mut tracks = Tracks {
        belt: concat!(
            "M0.5 2.35H38 Q39 2.35 39 3.35 Q39 4.75 40.4 4.75 H52.5 ",
            "M19 8.35H38 Q39 8.35 39 7.35 Q39 5.95 40.4 5.95 H52.5 ",
            "M24.5 8.35 V6.35 Q24.5 5.35 25.5 5.35 H33 Q34 5.35 34 4.35 V2.35"
        )
        .into(),
        pipe: "M0.7 8.35H10".into(),
        ..Tracks::default()
    };
    for (start, end, y) in [
        (1, 8, 2.35),
        (20, 37, 2.35),
        (20, 37, 8.35),
        (41, 52, 4.75),
        (41, 52, 5.95),
    ] {
        for i in start..=end {
            let x = i as f64 - 0.1;
            if (x - 24.5).abs() < 0.6 || (x - 34.).abs() < 0.6 {
                continue;
            }
            write!(tracks.arrows, "M{x:.2} {y:.2}m0 -.18l.2 .18-.2 .18").unwrap();
        }
    }
    tracks
        .arrows
        .push_str("M24.32 7.05l.18-.2 .18 .2 M33.82 3.81l.18-.2 .18 .2");
    s.push_str(r#"<g transform="scale(20)">"#);
    tracks.render(s, 20.);
    s.push_str("</g>");
    for (y, name, fill, stroke) in [
        (47., "电磁工厂 × 2", GREEN, TEAL),
        (167., "铸造厂 × 2", PEACH, RUST),
    ] {
        rect(s, [170., y - 24., 220., 48.], fill, stroke, 1.55, 3.);
        label(s, [280., y], name, 16.5, INK, "middle");
    }
    rect(s, [510., 89., 150., 36.], "#efeaf9", "#675391", 1.5, 3.);
    label(s, [585., 107.], "计量侧入  10/s", 16., INK, "middle");
    for (x, y, txt) in [
        (85., 18., "铜板  20/s"),
        (85., 139., "熔融铜  130/s"),
        (447., 18., "110/s"),
        (447., 139., "130/s"),
        (722., 18., "110 + 10 = 120/s"),
        (722., 139., "120/s"),
        (926., 64., "铜缆  240/s"),
    ] {
        label(s, [x, y], txt, 16.5, INK, "middle");
    }
    f.finish()
}

fn heating(data: &Value) -> String {
    let bounds = standalone::extent(data).unwrap();
    let pitch = 1032. / bounds[2];
    let end = 8. + pitch * bounds[3];
    let mut f = DiagramSvg::new(
        (end + 64.).ceil() as usize,
        "供热塔和热管覆盖低温科技包工厂",
    );
    f.panel(data, [14., 8.], pitch, bounds);
    f.key(
        end + 32.,
        &[
            ("热管", ORANGE),
            ("流体管", SKY),
            ("供热塔", "#ffa567"),
            ("低温工厂", GREEN),
            ("插件塔", "#d6e0ed"),
            ("传送带", STEEL),
        ],
    );
    f.finish()
}

fn compact(data: &Value) -> String {
    let mut f = DiagramSvg::new(946, "每种科技包每分钟 14,400 件的六产品工厂");
    let tile = 4.8;
    let x = 11.6;
    let y = 44.;
    label(&mut f.svg, [x, 23.], "左侧进料", 21., SUB, "start");
    label(
        &mut f.svg,
        [530., 23.],
        "Compact    主体 214 × 78",
        23.,
        INK,
        "middle",
    );
    label(&mut f.svg, [1048., 23.], "右侧出货", 21., SUB, "end");
    f.panel(data, [x, y], tile, [0., 0., 216., 78.]);
    let crops = [
        ([62., 0., 20., 18.], "A", "两侧直插", TEAL, 12.),
        (
            [154., 3., 20., 18.],
            "B",
            "相邻生产排共用插件塔",
            RUST,
            548.,
        ),
    ];
    for (bounds, tag, title, col, left) in crops {
        let [i, j, w, h] = bounds;
        let panel = [x + i * tile, y + j * tile, w * tile, h * tile];
        rect(&mut f.svg, panel, "none", WHITE, 6., 2.);
        rect(&mut f.svg, panel, "none", col, 3.5, 2.);
        let center = x + (i + w / 2.) * tile;
        rect(
            &mut f.svg,
            [center - 17., 8., 34., 32.],
            col,
            "none",
            0.,
            3.,
        );
        label(&mut f.svg, [center, 23.], tag, 22., WHITE, "middle");
        line(
            &mut f.svg,
            &format!("M{center:.1} 40V{:.1}", y + j * tile),
            col,
            2.5,
        );
        f.heading(left, 453., tag, title, col);
        f.panel(data, [left, 483.], 25., bounds);
    }
    f.finish()
}
fn english(mut svg: String) -> String {
    for (term, translation) in [
        ("轻质框架", "LDS"),
        ("铸铜缆", "Cable"),
        ("铸铁板", "Iron plate"),
        ("铜缆", "Cable"),
        ("绿板", "Circuit"),
        ("铁箱", "Chest"),
        ("蓝瓶", "Blue"),
        ("红瓶", "Red packs"),
        ("内燃机", "Engine"),
        ("氟酮冷却", "Cooling"),
        ("低温科技包", "Cryogenic"),
        ("电炉", "Iron"),
        ("塔", "B"),
        ("供热", "Heat"),
        (
            "祝融星上两种工艺合流生产铜缆",
            "Copper cable from two processes on Vulcanus",
        ),
        ("电磁工厂 × 2", "Electromagnetic plant × 2"),
        ("铸造厂 × 2", "Foundry × 2"),
        ("铜板  20/s", "Copper plates  20/s"),
        ("熔融铜  130/s", "Molten copper  130/s"),
        ("计量侧入  10/s", "Metered  10/s"),
        ("铜缆  240/s", "Copper cable  240/s"),
        ("接口", "Port"),
        ("传送带", "Belt"),
        ("地下带口", "Tunnel"),
        ("管道", "Pipe"),
        ("机械臂", "Arm"),
        ("运算器", "Control"),
        ("电力设施", "Power"),
        (
            "供热塔和热管覆盖低温科技包工厂",
            "Heating a cryogenic science factory",
        ),
        ("供热塔", "Heating tower"),
        ("低温工厂", "Cryogenic plant"),
        ("热管", "Heat pipe"),
        ("流体管", "Pipe"),
        ("插件塔", "Beacon"),
        (
            "每种科技包每分钟 14,400 件的六产品工厂",
            "Six packs at 14,400 per minute each",
        ),
        ("Compact    主体 214 × 78", "Compact   214 × 78"),
        ("左侧进料", "Inputs on the left"),
        ("右侧出货", "Outputs on the right"),
        ("两侧直插", "Direct insertion from both sides"),
        ("相邻生产排共用插件塔", "Beacons shared by adjacent rows"),
    ] {
        svg = svg.replace(&format!(">{term}<"), &format!(">{translation}<"));
    }
    svg.replace("Microsoft YaHei, Noto Sans CJK SC, Source Han Sans SC, PingFang SC, SimHei, Noto Sans SC, Arial","Arial, Liberation Sans, Noto Sans, sans-serif")
}
