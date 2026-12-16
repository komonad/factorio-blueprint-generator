use super::*;
use serde_json::Value;

#[test]
fn limits_inventory_only_when_an_input_can_spoil_before_pickup() {
    let feed = |item: &str, rate: f64, distance: i32| {
        let mut b = Board::default();
        let id = b.port(P(0, 2), item, false).unwrap();
        limit_inventory(
            &mut b,
            id,
            item,
            rate,
            &[Flow::new(item, rate, P(distance, 2), E)],
        );
        b.entities[id].attrs["belt_stack_size_override"].clone()
    };
    assert_eq!(feed("nutrients", 0.3, 16), 1);
    assert_eq!(feed("iron-plate", 0.3, 16), Value::Null);
    assert_eq!(feed("nutrients", 50., 16), Value::Null);
    assert_eq!(feed("nutrients", 50., 600), 2);
}

#[test]
fn the_last_pickup_sets_the_shelf_life_bound() {
    let mut b = Board::default();
    let id = b.port(P(0, 2), "nutrients", false).unwrap();
    let pins = [Flow::new("nutrients", 2., P(6, 2), E)];
    b.add(BULK, P(30, 3), N, json!({})).unwrap();
    b.tag(P(30, 3), "bioflux");
    limit_inventory(&mut b, id, "nutrients", 2., &pins);
    assert!(b.entities[id].attrs["belt_stack_size_override"].is_null());
    b.tag(P(30, 3), "nutrients");
    limit_inventory(&mut b, id, "nutrients", 2., &pins);
    assert_eq!(b.entities[id].attrs["belt_stack_size_override"], 1);
}

#[test]
fn extraction_uses_full_stacks_with_sufficient_service_capacity() {
    for (rate, n) in [(3., 4), (30., 4), (31., 8), (53., 8), (54., 12), (72., 12)] {
        assert_eq!(
            product_slots("iron-plate", rate, 16)["override_stack_size"],
            n
        );
    }
    assert_eq!(product_slots("iron-plate", 73., 16), json!({}));
    assert_eq!(product_slots("iron-plate", 1., 1), json!({}));
    assert_eq!(product_slots("iron-plate", 7., 4), json!({}));
}

#[test]
fn merging_many_slow_hands_preserves_the_terminal_lane_rate() {
    let item = "iron-plate";
    let lane = crate::fabric::express_lane_capacity(item);
    assert_eq!(lane, 90.);
    for (total, arms) in [(24., 4.), (48., 6.), (64., 16.), (72., 14.), (120., 20.)] {
        let batch = product_slots("iron-plate", total / arms, 16)["override_stack_size"]
            .as_u64()
            .unwrap();
        assert_eq!(batch % 4, 0);
        let bottleneck = if total <= lane {
            lane
        } else {
            data().belt_rate(item) / 2.
        };
        assert!(batch.min(4) as f64 * bottleneck / 4. + EPS >= total);
    }
}

#[test]
fn assign_four_sides_with_multiple_coolant_connections() {
    let cfg = json!({"surface":"aquilo",
        "per_min":{"quantum-processor":825,"fluoroketone-hot":1500},
        "recipes":{"quantum-processor":"quantum-processor","fluoroketone-hot":"quantum-processor"},
        "raw":["carbon-fiber","fluoroketone-cold","lithium-plate","processing-unit","superconductor","tungsten-carbide"]});
    let job = Job::parse(&cfg.to_string()).unwrap();
    let plan = crate::plan::for_layout(&job).unwrap();
    let cells = build(&job, &plan, 15).unwrap();
    assert!(cells.len() >= 2);
    for c in cells {
        assert_eq!(c.inputs.len(), 5);
        assert_eq!(c.board.pipes.len(), 2);
        assert_eq!(c.board.faces.len(), 4);
        assert_eq!(c.outputs.first().unwrap().name, "quantum-processor");
        let mut pins = BTreeSet::new();
        for flow in c.inputs {
            let q = flow.pin.before();
            assert!(c.board.get(q).is_none() && c.board.reserved.contains(&q) && pins.insert(q));
        }
    }
}
#[test]
fn split_busy_lanes_without_adding_hands_or_starving_an_ingredient() {
    let feed = |a, b| {
        [
            Stream {
                name: "copper-cable".into(),
                rate: a,
            },
            Stream {
                name: "steel-plate".into(),
                rate: b,
            },
        ]
    };
    let balanced = feed(100., 100.);
    assert_eq!(
        dedicated(&balanced, 2, 1.1, 2),
        Some(vec!["copper-cable", "steel-plate"])
    );
    assert_eq!(dedicated(&feed(100., 20.), 2, 1.1, 2), None);
    assert_eq!(dedicated(&feed(80., 45.), 1, 1.1, 2), None);
    assert_eq!(
        dedicated(&feed(80., 45.), 1, 1.1, 3),
        Some(vec!["copper-cable", "copper-cable", "steel-plate"])
    );
}
