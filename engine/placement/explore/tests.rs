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
    let (candidate, _) = sample::fresh(&job, &plan, 0, &mut Twister::new(job.seed)).unwrap();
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
