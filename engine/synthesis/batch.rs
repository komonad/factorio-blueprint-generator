//! Merge compatible direct suppliers behind stock-controlled buffers.
use super::Block;
use crate::board::*;
use crate::catalog::data;
use crate::inserters::{extract_capacity, throughput};
use crate::plan::{Plan, EPS};
use crate::switching::buffer_pair;

pub(super) fn coalesce(plan: &Plan, block: &Block) -> Option<Block> {
    let c = &block.cell;
    let b = &c.board;
    if c.services.len() != 3
        || !b.wires.is_empty()
        || !b.tunnels.is_empty()
        || !b.tails.is_empty()
        || c.outputs.is_empty()
        || b.entities
            .iter()
            .any(|e| e.name == BEACON || e.name == "steel-chest")
    {
        return None;
    }
    let service = c.services.iter().find(|s| s.step == c.step)?;
    let &[center] = service.centers.as_slice() else {
        return None;
    };
    let target = plan.processes.get(c.step)?;
    let (product, amount) = target.solid_output()?;
    if target.outputs.len() != 1
        || target.inputs.keys().any(|k| data().is_fluid(k))
        || c.outputs.iter().any(|o| o.name != product)
    {
        return None;
    }
    let side = data().machines[&target.machine].size;
    let left = center.0 - side / 2;
    let inside = |p: P| p.0 >= left && p.0 < left + side;
    if side < 3 || c.inputs.iter().chain(&c.outputs).any(|f| !inside(f.pin.p)) {
        return None;
    }
    let qty = c.outputs.iter().map(|f| f.rate).sum::<f64>();
    let runs = qty / amount;
    if !runs.is_finite() || runs <= 0. {
        return None;
    }
    let mut suppliers = Vec::new();
    for s in c.services.iter().filter(|s| s.step != c.step) {
        let op = plan.processes.get(s.step)?;
        let (item, yield_each) = op.solid_output()?;
        let &[p] = s.centers.as_slice() else {
            return None;
        };
        if op.machine != "foundry" || inside(p) || c.inputs.iter().any(|f| f.name == item) {
            return None;
        }
        let rate = runs * target.inputs.get(item)?;
        if rate > s.required * yield_each + EPS {
            return None;
        }
        suppliers.push((s.step, rate));
    }
    // Preserve the consumer's belts and hands. No connector crossing the
    // replacement boundary can be cut without invalidating the local graph.
    let mut board = Board::default();
    let mut discharge = 0.;
    for e in &b.entities {
        if !e.tiles().any(inside) {
            continue;
        }
        if !e.tiles().all(inside) {
            return None;
        }
        if e.name.ends_with("inserter") {
            let pickup = e.pos.step(e.d, 1);
            let drop = e.pos.step(e.d, -1);
            if !inside(pickup) || !inside(drop) {
                return None;
            }
            if b.get(pickup).is_some_and(|m| m.pos == center) {
                discharge += if e.name == STACK {
                    let count = e.attrs["override_stack_size"].as_u64().unwrap_or(16);
                    extract_capacity(data().stack(product).min(count as usize))
                } else {
                    throughput(&e.name, "extract")
                };
            }
        }
        board.insert(e.clone()).ok()?;
        // A retained belt can end on the edge of the consumer. The next
        // tile remains clear so a crossing line cannot collect its cargo.
        if e.name.ends_with("transport-belt") {
            let end = e.pos.step(e.d, 1);
            if b.reserved.contains(&end) {
                board.reserved.insert(end);
            }
        }
    }
    if discharge + EPS < qty || board.get(center)?.recipe != target.recipe {
        return None;
    }
    board
        .reserved
        .extend(b.reserved.iter().copied().filter(|p| inside(*p)));
    // Internal consumers impose backpressure. At an open factory outlet the
    // discharge arms can sustain a higher drain than the specified demand.
    let burst = if plan.outputs_s.contains_key(product) {
        ((discharge / amount).min(target.capacity(7)) / runs).max(1.)
    } else {
        1.
    };
    let (sources, details) =
        buffer_pair(&mut board, plan, center, suppliers.try_into().ok()?, burst)?;
    let mut result = block.clone();
    result.cell.board = board;
    result.cell.services = vec![service.clone()];
    result.cell.services.extend(sources);
    result.details["switch"] = details;
    result.finish().ok()
}

#[cfg(test)]
mod tests {
    use crate::plan::{for_layout, Job};
    use crate::synthesis::{lower, Block};
    use serde_json::json;

    fn supplier(enabled: bool, same_modules: bool) -> Block {
        let config = json!({
            "per_min":{"logistic-science-pack":14400},
            "raw":["molten-iron","inserter"],
            "design":{"shared":true,"fold":false,"pair":true,"star":false,
                "feed_mode":"forward","pair_bus":false,"switches":true},
            "constraints":{"switches":enabled},
            "productivity_modules":{"casting-iron":if same_modules {4} else {3}}
        });
        let job = Job::parse(&config.to_string()).unwrap();
        let plan = for_layout(&job).unwrap();
        let graph = lower(&job, &plan, 0).unwrap();
        graph
            .blocks
            .into_iter()
            .find(|row| row.details["item"] == "transport-belt")
            .unwrap()
    }

    #[test]
    fn paired_outputs_keep_independent_pins_when_their_suppliers_share_a_foundry() {
        let row = supplier(true, true);
        let switch = &row.details["switch"];
        assert_eq!(row.cell.count, 2);
        assert_eq!(row.cell.outputs.len(), 2);
        assert_eq!(switch["rates"], json!([40., 40.]));
        assert_eq!(switch["stock"], json!([160, 320]));
        assert_eq!(switch["bins"].as_array().unwrap().len(), 2);
        assert_eq!(crate::switching::guards(&row.cell.board).len(), 1);
        for other in [supplier(false, true), supplier(true, false)] {
            assert_eq!(other.cell.count, 3);
            assert!(other.cell.board.wires.is_empty());
            assert_eq!(other.cell.outputs.len(), row.cell.outputs.len());
            for (a, b) in row.cell.outputs.iter().zip(&other.cell.outputs) {
                assert_eq!((a.pin.p, a.pin.d, a.rate), (b.pin.p, b.pin.d, b.rate));
            }
        }
    }
}
