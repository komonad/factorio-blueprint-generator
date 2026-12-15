use super::*;

#[test]
fn reordered_outlets_are_priced_at_their_target_positions() {
    let inlets = BTreeMap::new();
    let balanced = BTreeSet::new();
    let policy = InletPolicy {
        inlets: &inlets,
        balanced: &balanced,
        reserve: None,
        weight: 0.,
        optimize: true,
    };
    let taps = [(P(20, 2), 180.), (P(13, 8), 60.), (P(15, 11), 180.)];
    let supply = Supply::prepare(&taps, 2, true, policy).unwrap();
    assert_ne!(supply.order, vec![0, 1, 2]);
    for (i, &j) in supply.order.iter().enumerate() {
        assert_eq!((supply.points[i], supply.rates[i]), taps[j]);
    }
    let cost: i32 = supply
        .order
        .iter()
        .enumerate()
        .map(|(i, &j)| {
            let (P(_, y), _) = taps[j];
            (y - i as i32 - 5).abs()
        })
        .sum();
    assert_eq!(supply.vertical(5, 0.), f64::from(cost));
    let fixed = Supply::prepare(
        &taps,
        2,
        true,
        InletPolicy {
            optimize: false,
            ..policy
        },
    )
    .unwrap();
    assert_eq!(fixed.order, supply.order);
    assert_eq!(fixed.points, taps.map(|x| x.0));
    assert_ne!(fixed.vertical(5, 0.), supply.vertical(5, 0.));
}

#[test]
fn no_quote_for_a_splitter_bank_without_an_empty_interval() {
    let inlets = BTreeMap::new();
    let balanced = BTreeSet::new();
    let policy = InletPolicy {
        inlets: &inlets,
        balanced: &balanced,
        reserve: None,
        weight: 1.,
        optimize: true,
    };
    let supply = Supply::prepare(&[(P(14, 2), 98.), (P(30, 8), 117.)], 1, false, policy).unwrap();
    let mut board = Board::default();
    let (_, count, peak) = supply.estimate(&board, 10, policy.weight).unwrap();
    assert_eq!(count, 1);
    assert!((peak - 215. / 240.).abs() <= EPS);
    board.reserved.extend((0..10).map(|y| P(1, y)));
    assert!(supply.estimate(&board, 10, policy.weight).is_none());
}

fn feed_group(rates: &[f64]) -> Graph {
    let mut g = Graph::default();
    for (owner, &q) in rates.iter().enumerate() {
        let mut block = crate::synthesis::Block::new("row", 0);
        block.inlet("iron-plate", q, Pin::new(P(0, 0), E), true);
        g.blocks.push(block);
        g.external.push(Endpoint { owner, port: 0 });
    }
    g
}

#[test]
fn frontage_depends_on_the_loader_count_and_fanout() {
    let capacity = data().belt_rate("iron-plate");
    let graph = feed_group(&[capacity * 0.8; 8]);
    assert!(crowded(&graph, 1));
    assert!(!crowded(&graph, 2));
    assert!(!crowded(&feed_group(&[capacity; 8]), 1));
}

#[test]
fn header_depth_is_measured_after_terminal_grouping() {
    let capacity = data().belt_rate("iron-plate");
    let graph = feed_group(&[capacity / 2.; 2]);
    let mut b = Board::default();
    b.belt(P(2, 1), E).unwrap();
    b.belt(P(2, 3), E).unwrap();
    let mut size = P(12, 6);
    let mut offsets = [P(2, 1), P(2, 3)];
    let inputs = BTreeMap::from([("iron-plate".to_owned(), 1)]);
    let policy = InletPolicy {
        inlets: &inputs,
        balanced: &BTreeSet::new(),
        reserve: None,
        weight: 1.,
        optimize: false,
    };
    reserve_frontage(&graph, &mut b, &mut size, &mut offsets, policy).unwrap();
    assert_eq!(size, P(14, 6));
    assert_eq!(offsets, [P(4, 1), P(4, 3)]);
    assert!(offsets.iter().all(|&p| b.get(p).is_some()));
    reserve_frontage(&graph, &mut b, &mut size, &mut offsets, policy).unwrap();
    assert_eq!(size, P(14, 6));
}
