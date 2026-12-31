//! Analytical boundary checks using case9 branch 4–5 and bus 5 demand.
//! Normalize costs to one and vary constraints to isolate each disjunction.
use teplan_core::*;

const LOAD: f64 = 90.;
const B: f64 = 100. / 0.092;

fn branch() -> Line {
    Line {
        from: 0,
        to: 1,
        mw: 250.,
        b: Some(B),
        shift: 0.,
        cost: None,
        replaces: None,
    }
}

fn radial() -> Network {
    Network {
        buses: 2,
        angle: LOAD / B,
        n1: false,
        lines: vec![branch()],
        generators: vec![Generator {
            bus: 0,
            marginal: 0.,
            renewable: true,
        }],
        firm: vec![],
        stages: vec![Stage {
            discount: 1.,
            snapshots: vec![Snapshot {
                hours: 1.,
                load: vec![0., LOAD],
                available: vec![LOAD],
            }],
        }],
    }
}

#[test]
fn absent_parallel_line_has_no_kvl() {
    let mut n = radial();
    n.lines.push(Line {
        cost: Some(vec![1.]),
        ..branch()
    });
    let plan = n.optimize(true).unwrap().unwrap();
    assert_eq!(plan.stages[0].dispatch[0].flows, [LOAD, 0.]);
    assert_eq!(plan.total, 0.);
}

#[test]
fn exclusive_reconductoring_or_shift() {
    let mut n = radial();
    n.angle /= 2.;
    n.lines.push(Line {
        cost: Some(vec![LOAD]),
        replaces: Some(0),
        b: Some(2. * B),
        ..branch()
    });
    n.lines.push(Line {
        cost: Some(vec![1.]),
        replaces: Some(0),
        shift: n.angle,
        ..branch()
    });
    let study = n.study().unwrap();
    assert!(study.baseline.is_none());
    assert_eq!(study.plan.stages[0].active_candidates, [2]);
    let h = &study.plan.stages[0].dispatch[0];
    assert_eq!(h.flows, [0., 0., LOAD]);
    assert!((h.angles[0] - h.angles[1] - n.angle).abs() < 1e-9);
    n.lines.pop();
    let plan = n.optimize(true).unwrap().unwrap();
    assert_eq!(plan.stages[0].dispatch[0].flows, [0., LOAD]);
}

#[test]
fn candidate_outage_needs_independent_path() {
    let mut n = radial();
    n.n1 = true;
    n.lines[0].cost = Some(vec![1.]);
    assert!(n.optimize(true).unwrap().is_none());
    n.lines.push(Line {
        b: None,
        cost: Some(vec![1.]),
        ..branch()
    });
    let plan = n.optimize(true).unwrap().unwrap();
    assert_eq!(plan.stages[0].active_candidates, [0, 1]);
    assert_eq!(plan.stages[0].outages_checked, 2);
}

#[test]
fn mtdc_balance_and_capacity_deferral() {
    let mut n = radial();
    n.buses = 4;
    n.stages[0].snapshots[0].load = vec![0., LOAD / 2., LOAD / 2., 0.];
    n.lines = (0..3)
        .map(|i| Line {
            from: i,
            to: 3,
            b: None,
            cost: Some(vec![1.]),
            ..branch()
        })
        .collect();
    n.firm = (1..3)
        .map(|bus| Firm {
            bus,
            mw: LOAD,
            rental: 1.,
            marginal: 1.,
        })
        .collect();
    let study = n.study().unwrap();
    assert_eq!(
        study.plan.stages[0].dispatch[0].flows,
        [LOAD, -LOAD / 2., -LOAD / 2.]
    );
    let benefits = study.benefits.unwrap();
    assert_eq!(benefits.capacity_deferral, LOAD);
    assert_eq!(benefits.apc_savings, LOAD);
    assert_eq!(benefits.curtailment_reduction_mwh, LOAD);
    assert_eq!(benefits.net, 2. * LOAD - 3.);
}

#[test]
fn rejects_invalid_indices() {
    let mut n = radial();
    n.lines[0].to = n.buses;
    assert!(n.study().is_err());
}

#[test]
fn representative_hours_change_build_threshold() {
    let mut n = radial();
    n.lines[0].cost = Some(vec![LOAD]);
    n.firm.push(Firm {
        bus: 1,
        mw: LOAD,
        rental: 0.5,
        marginal: 1.,
    });
    n.stages[0].snapshots[0].hours = 0.25;
    assert_eq!(n.optimize(true).unwrap().unwrap().investment, 0.);
    n.stages[0].snapshots.push(Snapshot {
        hours: 0.75,
        load: vec![0., LOAD],
        available: vec![LOAD],
    });
    let result = n.study().unwrap();
    assert_eq!(result.plan.investment, LOAD);
    assert_eq!(result.plan.stages[0].dispatch.len(), 2);
    assert_eq!(result.benefits.unwrap().net, LOAD / 2.);
}
