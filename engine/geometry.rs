//! Tile geometry shared by placement, blueprint inspection, and diagrams.
use crate::board::{dimensions, P};
use crate::catalog::data;

pub fn footprint(name: &str, turns: u8) -> (i32, i32) {
    let P(w, h) = dimensions(name, turns);
    (w, h)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Socket {
    pub fluid: String,
    pub dx: i32,
    pub dy: i32,
    pub primary: bool,
    pub direction: u8,
    pub inlet: bool,
}

pub fn heating_sockets() -> impl Iterator<Item = (i32, i32, u8)> {
    data().thermal.ports.iter().map(|&(x, y, d)| {
        let dir = d as u8 / 4;
        let P(i, j) = P(x, y).step(dir, 1);
        (i, j, dir)
    })
}

fn adjacent(x: f64, y: f64, rotation: u8) -> P {
    let (mut x, mut y) = (x, y);
    for _ in 0..rotation {
        (x, y) = (-y, x);
    }
    P(x.floor() as i32, y.floor() as i32)
}

/// Return pipe tile offsets relative to the floored machine center.
/// Rotation and socket directions count clockwise quarter turns from north.
pub fn fluid_sockets(kind: &str, recipe_name: &str, rotation: u8) -> Result<Vec<Socket>, String> {
    let db = data();
    let recipe = db
        .recipes
        .get(recipe_name)
        .ok_or_else(|| format!("未知配方 {recipe_name}"))?;
    let m = db
        .machines
        .get(kind)
        .ok_or_else(|| format!("未知建筑 {kind}"))?;
    let rotation = rotation % 4;
    let mut result = Vec::new();
    for (stream, quantities) in [("input", &recipe.inputs), ("output", &recipe.outputs)] {
        let sockets: Vec<_> = m.fluid_ports.iter().filter(|p| p.0 == stream).collect();
        let shared = recipe.shared_sockets.get(kind).and_then(|v| v.get(stream));
        let indices = recipe.socket_indices.get(kind).and_then(|v| v.get(stream));
        for (i, (k, _)) in quantities
            .iter()
            .filter(|(k, _)| db.is_fluid(k))
            .enumerate()
        {
            let idx = indices.map_or(i, |v| v[i]);
            let mut active = vec![idx];
            if let Some(group) = shared.and_then(|v| v.get(i)) {
                active.extend(group.iter().copied().filter(|&j| j != idx));
            }
            for j in active {
                let (_, d, x, y) = *sockets.get(j).ok_or("设备缺少配方所需的流体接口")?;
                let face = (*d as u8 / 4 + rotation) % 4;
                let offset = adjacent(*x, *y, rotation).step(face, 1);
                result.push(Socket {
                    fluid: k.clone(),
                    dx: offset.0,
                    dy: offset.1,
                    primary: j == idx,
                    direction: face,
                    inlet: stream == "input",
                });
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotates_and_reverses_flow_at_coolant_ports() {
        let r = fluid_sockets("cryogenic-plant", "fluoroketone-cooling", 0).unwrap();
        let t = fluid_sockets("cryogenic-plant", "fluoroketone-cooling", 1).unwrap();
        assert_eq!(r.len(), 6);
        for (a, b) in r.iter().zip(&t) {
            assert_eq!((-a.dy, a.dx), (b.dx, b.dy));
            assert_eq!(b.direction, (a.direction + 1) % 4);
            assert_eq!(a.inlet, a.fluid == "fluoroketone-hot");
        }
    }
    #[test]
    fn rectangular_footprints_follow_rotation() {
        assert_eq!(footprint("decider-combinator", 0), (1, 2));
        assert_eq!(footprint("decider-combinator", 1), (2, 1));
        assert_eq!(footprint("turbo-splitter", 3), (1, 2));
    }
}
