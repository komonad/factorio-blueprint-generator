use super::*;

fn line(length: i32, d: u8) -> Answer<(Board, Supply)> {
    let mut b = Board::default();
    let first = if matches!(d, W | N) {
        P(0, 0).step(d, 1 - length)
    } else {
        P(0, 0)
    };
    b.port(first, "water", false)?;
    for x in 1..length {
        b.pipe(first.step(d, x), "water")?;
    }
    let last = first.step(d, length - 1);
    Ok((
        b,
        Supply {
            name: "water".into(),
            feeds: Points::from([first]),
            protected: Points::from([first, last]),
            loads: BTreeMap::from([(last, vec![(last, 650.)])]),
        },
    ))
}

#[test]
fn the_inlet_and_buried_distance_count_towards_extent() -> Answer<()> {
    for length in [LIMIT, LIMIT + 1, GAME_LIMIT, GAME_LIMIT + 1] {
        let mut b = Board::default();
        b.port(P(0, 0), "water", false)?;
        let mut x = 1;
        while x + 10 < length {
            b.underground(P(x, 0), P(x + 10, 0), E, 3)?;
            x += 11;
        }
        for i in x..length {
            b.pipe(P(i, 0), "water")?
        }
        assert_eq!(check(&b, LIMIT).is_ok(), length <= LIMIT);
        assert_eq!(check(&b, GAME_LIMIT).is_ok(), length <= GAME_LIMIT);
    }
    let mut b = Board::default();
    assert!(b.underground(P(0, 1), P(11, 1), E, 3).is_err());
    assert!(b.entities.is_empty());
    b.add("pipe-to-ground", P(0, 1), W, json!({}))?;
    b.add("pipe-to-ground", P(11, 1), E, json!({}))?;
    b.tunnels.push(Tunnel {
        a: P(0, 1),
        b: P(11, 1),
        d: E,
        layer: 3,
    });
    assert!(check(&b, LIMIT).is_err());
    Ok(())
}

#[test]
fn direction_follows_the_source_and_wire_ids_survive() -> Answer<()> {
    for d in [N, E, S, W] {
        let (mut b, supply) = line(LIMIT + 1, d)?;
        let a = b.add("constant-combinator", P(350, 5), N, json!({}))?;
        let z = b.add("constant-combinator", P(350, 6), N, json!({}))?;
        b.wire(a, z, 1);
        let g = Graph::read(&b)?;
        let nodes = g.over(LIMIT).pop().unwrap();
        let cut = cuts(&b, &g, &nodes, &supply).remove(0);
        assert_eq!(cut.d, d);
        remove(&mut b, cut.pair);
        pump(&mut b, cut.pair[1], cut.d, &supply.name)?;
        let e = b.entities.last().unwrap();
        assert!(e.attrs.get("quality").is_none());
        assert_eq!(e.tiles().collect::<Points>(), Points::from(cut.pair));
        assert_eq!(b.entities[b.wires[0][0] - 1].pos, P(350, 5));
        assert_eq!(b.entities[b.wires[0][2] - 1].pos, P(350, 6));
        check(&b, LIMIT)?;
    }
    Ok(())
}

#[test]
fn capacity_is_per_machine_even_with_shared_socket_faces() -> Answer<()> {
    let (b, mut supply) = line(LIMIT + 6, E)?;
    let machine = P(LIMIT + 5, 0);
    let g = Graph::read(&b)?;
    let nodes = g.over(LIMIT).pop().unwrap();
    supply.loads.insert(P(LIMIT + 4, 0), vec![(machine, 650.)]);
    assert_eq!(supply.flow(&nodes), 650.);
    supply
        .loads
        .get_mut(&machine)
        .unwrap()
        .push((P(400, 0), 650.));
    assert_eq!(supply.flow(&nodes), 1300.);
    assert!(cuts(&b, &g, &nodes, &supply).is_empty());
    Ok(())
}

#[test]
fn a_short_loop_can_contain_more_than_three_hundred_pipes() -> Answer<()> {
    let mut b = Board::default();
    for x in 0..201 {
        for y in [0, 2] {
            b.pipe(P(x, y), "water")?;
        }
    }
    for x in [0, 200] {
        b.pipe(P(x, 1), "water")?;
    }
    check(&b, LIMIT)
}

#[test]
fn a_shared_inlet_feeds_separate_pressure_domains_in_parallel() -> Answer<()> {
    let (mut b, mut supply) = line(LIMIT + 40, E)?;
    b.port(P(0, 1), "water", false)?;
    supply.feeds.insert(P(0, 1));
    supply.protected.insert(P(0, 1));
    let end = P(LIMIT + 39, 0);
    supply.loads.get_mut(&end).unwrap()[0].1 = 3600.01;
    let job = Job::parse(r#"{"per_min":{"steel-plate":1200}}"#)?;
    let size = P(LIMIT + 41, 12);
    let g = Graph::read(&b)?;
    let group = g.over(LIMIT).pop().unwrap();
    bank::install(&mut b, &g, size, &job, &supply, &group)?;
    let g = Graph::read(&b)?;
    let head = g.flood(P(0, 0), &[]);
    let tail = g.flood(end, &[]);
    assert!(head.is_superset(&supply.feeds));
    assert!(head.is_disjoint(&tail));
    let mut count = 0;
    for e in b.entities.iter().filter(|e| e.name == "pump") {
        count += 1;
        let back = if matches!(e.d, N | W) {
            e.pos
        } else {
            e.pos.step(e.d, -1)
        };
        assert!(head.contains(&back.step(e.d, -1)));
        assert!(tail.contains(&back.step(e.d, 2)));
        assert!(e.attrs.get("quality").is_none());
    }
    assert_eq!(count, 4);
    assert!(b
        .occ
        .keys()
        .all(|q| q.0 > 0 && q.0 < size.0 - 1 || supply.feeds.contains(q)));
    check(&b, LIMIT)
}

#[test]
fn no_cut_on_a_ring_without_a_bridge() -> Answer<()> {
    let (mut b, supply) = line(LIMIT + 3, E)?;
    for x in 0..LIMIT + 3 {
        b.pipe(P(x, 2), "water")?;
    }
    for x in [0, LIMIT + 2] {
        b.pipe(P(x, 1), "water")?;
    }
    let g = Graph::read(&b)?;
    let nodes = g.over(LIMIT).pop().unwrap();
    assert!(cutsets(&b, &g, &nodes, &supply, true).is_empty());
    Ok(())
}
