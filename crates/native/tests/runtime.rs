use audition_native::{
    motion::Switch,
    plan::{Guard, Plan, Run, Sheets},
    runtime::*,
};
use tacet::{Compare, Condition};

fn guard(name: &str, value: i32) -> Guard {
    Guard {
        condition: Condition::term(name, Compare::Eq, value),
        text: String::new(),
    }
}
fn plan() -> Plan {
    let mut p = Plan::default();
    p.motion.domains.insert("x".into(), [0, 1, 2].into());
    p.motion.switches.push(Switch {
        variable: "x".into(),
        variables: vec!["x".into()],
        positions: (0..3).map(|i| vec![("x".into(), i)]).collect(),
        moves: true,
        ..Default::default()
    });
    p
}
#[test]
fn no_reader_inert_and_pair_are_distinct() {
    let mut p = plan();
    let check = |p: &Plan| {
        p.analyze()
            .findings
            .into_iter()
            .map(|f| f.code())
            .collect::<Vec<_>>()
    };
    assert_eq!(check(&p), ["SWITCH001"]);
    p.gates.push(guard("x", 0));
    assert_eq!(check(&p), ["SWITCH002"]);
    p.motion.channels.push(audition_native::motion::Channel {
        reads: guard("x", 1).condition.meaning().map(|b| u32::from(*b)),
        meshes: [0].into(),
        kinds: [audition_native::motion::Output::Geometry].into(),
    });
    assert_eq!(p.analyze().incomplete, ["x"]);
    p.sample(|pos| pos[0].1 % 2);
    assert_eq!(check(&p), ["SWITCH003"]);
    p.sample(|pos| pos.clone());
    assert!(check(&p).is_empty());
}
#[test]
fn unknown_domain_is_not_proof() {
    let mut p = plan();
    p.runs.push(Run {
        mesh: "m".into(),
        component: 0,
        first: 0,
        count: 3,
        guard: guard("game", 1),
    });
    p.defaults.insert("game".into());
    p.sheets.push(Sheets {
        mesh: "m".into(),
        component: 0,
        original: false,
        removed: false,
        runs: 0,
        assignments: vec![Some(guard("x", 9))],
    });
    assert_eq!(p.analyze().findings[1].code(), "DRAW003");
    p.sheets[0].runs = 1;
    p.runs[0].guard = guard("x", 9);
    let a = p.analyze();
    assert_eq!(a.findings[1].code(), "DRAW001");
    assert_eq!(a.findings[2].code(), "DRAW002");
    p.sheets[0].removed = true;
    p.runs[0].guard = guard("x", 2);
    assert_eq!(p.analyze().findings.len(), 1);
}
#[test]
fn host_evidence_must_match() {
    let mut e = Evidence::new("test".into(), "a", "b");
    e.observed = Some(Observations {
        builds: [1, 2].into(),
        records: vec![("lost".into(), None); 2],
        ..Default::default()
    });
    e.pulls = Some(Pulls {
        requests: vec![("fit".into(), vec!["a".into()])],
        meshes: vec![["a".into()].into()],
        current: Some("new".into()),
        baked: Some("old".into()),
        refusals: vec![("fit".into(), "bad".into())],
    });
    e.textures = Some(Textures {
        object: "test".into(),
        lookups: vec![("a".into(), Matches::One), ("b".into(), Matches::Several)],
    });
    assert!(e.review("", false).issues.is_empty());
    let review = e.review(&e.fingerprint, false);
    assert_eq!(
        review.issues.iter().map(Issue::code).collect::<Vec<_>>(),
        ["OBSERVED001", "OBSERVED001", "TEXTURE001"]
    );
    assert_eq!(review.skipped[0].0, "pulls");
    e.pulls.as_mut().unwrap().baked = Some("new".into());
    assert_eq!(e.review(&e.fingerprint, false).issues[2].code(), "PULL001");
    assert!(holding(2, &["a".into(), "b".into()], |i, p| (i == 0) == (p == "a")).is_err());
}

#[test]
fn secondary_writes_are_readers_and_reachable_at_their_actual_values() {
    use audition_native::motion::{Channel, Live, Output};
    let mut p = plan();
    let s = &mut p.motion.switches[0];
    s.variables.push("rider".into());
    for (i, pos) in s.positions.iter_mut().enumerate() {
        pos.push(("rider".into(), i as i32));
    }
    p.motion.domains.insert("rider".into(), [0, 1, 2].into());
    let g = guard("rider", 1);
    p.motion.channels.push(Channel {
        reads: g.condition.meaning().map(|b| u32::from(*b)),
        meshes: [4].into(),
        kinds: [Output::Geometry].into(),
    });
    p.gates.push(g.clone());
    p.runs.push(Run {
        mesh: "m".into(),
        component: 0,
        first: 0,
        count: 3,
        guard: g.clone(),
    });
    p.sheets.push(Sheets {
        mesh: "m".into(),
        component: 0,
        original: true,
        removed: false,
        runs: 0,
        assignments: vec![Some(g)],
    });
    p.sample(|pos| pos[1].1);
    p.validate().unwrap();
    assert!(p.analyze().findings.is_empty());
    let reading = p.motion.readings().pop().unwrap();
    assert_eq!(reading.live, Live::Works { with: vec![] });
    assert_eq!(reading.meshes, [4]);
    p.runs[0].guard = guard("rider", 3);
    p.sheets[0].assignments = vec![Some(guard("rider", 3))];
    assert_eq!(p.analyze().findings.len(), 2);
    p.motion.defaults.insert("rider".into(), 3);
    assert!(p.analyze().findings.is_empty());
}

#[test]
fn malformed_position_is_not_an_inert_switch() {
    for pos in [
        vec![],
        vec![("x".into(), 1), ("X".into(), 0)],
        vec![("x".into(), 8)],
    ] {
        let mut p = plan();
        p.motion.switches[0].positions[1] = pos;
        assert!(p.validate().is_err());
    }
}

#[test]
fn a_shared_condition_never_gets_a_default_only_pair() {
    let mut p = plan();
    p.motion.shader_inputs.insert("x".into());
    p.gates.push(Guard {
        condition: guard("x", 1).condition.and(&guard("other", 1).condition),
        text: String::new(),
    });
    p.sample(|_| panic!("host must not draw this switch alone"));
    let a = p.analyze();
    assert!(a.findings.is_empty() && a.incomplete.is_empty());
}

#[test]
fn resetting_a_sibling_is_a_change_even_if_both_positions_reset_it() {
    use audition_native::motion::{Channel, Live, Output};
    let mut p = plan();
    p.motion.switches.push(Switch {
        variable: "reset".into(),
        variables: vec!["reset".into(), "x".into()],
        positions: (0..2)
            .map(|i| vec![("reset".into(), i), ("x".into(), 0)])
            .collect(),
        moves: true,
        ..Default::default()
    });
    p.motion.domains.insert("reset".into(), [0, 1].into());
    p.gates.push(guard("x", 1));
    p.motion.channels.push(Channel {
        reads: guard("x", 1).condition.meaning().map(|b| u32::from(*b)),
        meshes: [0].into(),
        kinds: [Output::Colour].into(),
    });
    let r = p.motion.readings();
    assert!(matches!(r[1].live, Live::Works { .. }));
    assert!(*r[1].when.at(|_| 1));
    assert!(!*r[1].when.at(|_| 0));
    p.sample(|pos| pos.last().unwrap().1);
    assert!(p.analyze().findings.is_empty());
}

#[test]
fn a_sample_cannot_override_a_distinct_channel_or_a_shape_drive() {
    use audition_native::motion::{Channel, Output};
    let mut p = plan();
    p.motion.switches[0].weights = vec![vec![0.0, 1.0, 0.0]];
    assert!(p.analyze().findings.is_empty());
    p.gates.push(guard("x", 1));
    p.sample(|pos| pos[0].1 % 2);
    assert!(p.analyze().findings.is_empty());
    p.motion.switches[0].weights.clear();
    p.sample(|pos| pos[0].1 % 2);
    p.motion.channels.push(Channel {
        reads: guard("x", 2).condition.meaning().map(|b| u32::from(*b)),
        meshes: [0].into(),
        kinds: [Output::Textures].into(),
    });
    assert!(p.analyze().findings.is_empty());

    p.motion.channels[0].kinds = [Output::Run].into();
    assert_eq!(p.analyze().findings[0].code(), "SWITCH003");
    p.motion.channels[0].kinds.insert(Output::Geometry);
    assert!(p.analyze().findings.is_empty());
}

#[test]
fn external_effects_need_no_draw_samples_or_missing_state_warning() {
    let mut calls = 0;
    for kind in 0..4 {
        let mut p = plan();
        p.gates.push(guard("x", 1));
        match kind {
            0 => p.motion.switches[0].effects.push("hide".into()),
            1 => p.motion.switches[0].weights.push(vec![0., 1., 0.]),
            2 => {
                p.motion.shader_inputs.insert("x".into());
            }
            _ => p.motion.switches[0].guard_reads.push("X".into()),
        }
        p.sample(|_| calls += 1);
        let a = p.analyze();
        assert!(a.incomplete.is_empty() && a.findings.is_empty());
    }
    assert_eq!(calls, 0);
}
