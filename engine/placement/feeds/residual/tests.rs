use super::*;

fn taps(points: &[(i32, i32)]) -> (Vec<Pin>, Vec<Option<Tail>>) {
    let mut starts = Vec::new();
    let mut tails = Vec::new();
    for &(x, y) in points {
        starts.push(Pin::new(P(x, y), E));
        let p = Pin::new(P(x + 2, y), E);
        tails.push(Some(Tail {
            world: p,
            local: p,
            capacity: 240.,
        }));
    }
    (starts, tails)
}

fn compare(count: usize, f: impl FnOnce(&Evaluation<'_>)) {
    let board = Board::default();
    let inlets = BTreeMap::new();
    let balanced = BTreeSet::new();
    let policy = InletPolicy {
        inlets: &inlets,
        balanced: &balanced,
        reserve: None,
        weight: 1.,
        optimize: true,
    };
    f(&Evaluation {
        board: &board,
        height: 32,
        count,
        capacity: 240.,
        tight: true,
        policy,
    });
}

#[test]
fn shorter_forests_can_justify_one_more_splitter() {
    let (starts, mut tails) = taps(&[(13, 8), (15, 10), (78, 11), (86, 12)]);
    tails[..2].fill(None);
    let need = [156., 156., 36., 36.];
    compare(2, |eval| {
        let deep = forest(&need, &starts, &tails, 2, 240., true, |_| {});
        assert_eq!(deep.len(), 2);
        let chosen = eval.select(&need, &starts, &tails, true);
        assert_eq!(chosen.len(), 1);
        assert_eq!(chosen[0].sources, vec![2]);
        assert_eq!(chosen[0].target, 3);
        let long = eval.score(&need, &starts, &tails, &deep).unwrap();
        let short = eval.score(&need, &starts, &tails, &chosen).unwrap();
        assert!(short.splitters > long.splitters);
        assert!(short.distance < long.distance);
        assert!(short.price(0.98) < long.price(0.98));
    });
}

#[test]
fn collinear_pickups_can_share_one_unsplit_trunk() {
    let (starts, tails) = taps(&[(6, 12), (18, 12), (28, 12)]);
    compare(1, |eval| {
        let need = [40., 73., 62.];
        let actions = eval.select(&need, &starts, &tails, true);
        let result = eval.score(&need, &starts, &tails, &actions).unwrap();
        assert_eq!(actions.len(), 2);
        assert_eq!(result.splitters, 0);
        assert!((result.peak - 175. / 240.).abs() < EPS);
    });
}

#[test]
fn branch_peak_and_transport_length_have_independent_bounds() {
    let lean = Score {
        distance: 31.,
        splitters: 2,
        peak: 0.87,
    };
    let shorter = Score {
        distance: 25.,
        peak: 1.,
        ..lean
    };
    assert!(!lean.dominates(shorter));
    assert!(!shorter.dominates(lean));
    assert!(lean.price(0.98) < shorter.price(0.98));
    assert!(lean.dominates(Score {
        splitters: 3,
        ..lean
    }));
}

#[test]
fn a_return_run_pays_for_an_additional_channel_on_shared_cuts() {
    let (starts, tails) = taps(&[(10, 8), (31, 8)]);
    let demand = [58., 58.];
    compare(1, |eval| {
        let quote = |from, to| {
            let action = Action {
                sources: vec![from],
                target: to,
                sizes: vec![182.],
            };
            eval.score(&demand, &starts, &tails, &[action]).unwrap()
        };
        let forward = quote(0, 1);
        let reverse = quote(1, 0);
        assert!(forward.dominates(reverse));
        assert!(reverse.distance - forward.distance > 2. * 21.);
    });
}

#[test]
fn forwarding_accounts_for_the_whole_downstream_path() {
    let (starts, tails) = taps(&[(6, 12), (18, 12), (28, 12)]);
    let actions = [
        Action {
            sources: vec![0],
            target: 1,
            sizes: vec![90.],
        },
        Action {
            sources: vec![1],
            target: 2,
            sizes: vec![60.],
        },
    ];
    compare(1, |eval| {
        assert!(eval
            .score(&[75., 66., 45.], &starts, &tails, &actions)
            .is_none());
    });
}
