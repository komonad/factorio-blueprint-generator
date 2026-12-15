use super::*;

#[test]
fn randrange_draws_reproduce_seeded_rejections() {
    let mut r = Twister::new(42);
    let values = [1, 2, 3, 4, 5, 7, 8, 9, 97, 2, 3, 1].map(|n| r.index(n));
    assert_eq!(values, [0, 0, 2, 2, 1, 1, 2, 1, 86, 0, 2, 0]);
    assert_eq!(r.next() >> 3, 17_063_198);
    assert_eq!(r.draw(), 0.029797219438070344);
}

#[test]
fn trial_policies_preserve_switch_and_tower_limits() {
    let job = Job::parse(r#"{"spm":14400,"constraints":{"switches":false},"towers":6}"#).unwrap();
    let plan = crate::plan::for_layout(&job).unwrap();
    let (candidate, _) = sample::fresh(&job, &plan, 0, 0, &mut Twister::new(job.seed)).unwrap();
    assert_eq!(candidate.design["towers"], 6);
    assert_eq!(candidate.design["switches"], false);
    assert!(!large(&candidate, &plan));
    assert!(job.design.is_empty());
    assert!(job.floor.is_empty());
    assert!(job.allocation.is_empty());
}

#[test]
fn dimension_limits_select_adaptive_strip_counts() {
    for source in [
        r#"{"spm":600,"max_interface":85}"#,
        r#"{"spm":600,"max_depth":192}"#,
        r#"{"spm":600,"constraints":{"max_interface_width":90}}"#,
        r#"{"spm":600,"constraints":{"max_depth":192}}"#,
    ] {
        assert!(!unrestricted(&Job::parse(source).unwrap()));
    }
    assert!(unrestricted(&Job::parse(r#"{"spm":600}"#).unwrap()));
}

#[test]
fn replay_rebuilds_the_drawn_graph_with_its_geometry_variant() {
    let job = Job::parse(include_str!("../../../examples/rocket-supplies.json")).unwrap();
    let plan = crate::plan::for_layout(&job).unwrap();
    let (cfg, generated) = sample::fresh(&job, &plan, 2, 7, &mut Twister::new(job.seed)).unwrap();
    let replay = sample::graph(&cfg, &plan, 7).unwrap();
    assert_eq!(cfg.design["seed"], 2);
    let geometry = |graph: &Graph| {
        graph
            .blocks
            .iter()
            .map(|block| (block.kind, block.cell.size, block.details.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(geometry(&generated), geometry(&replay));
}
