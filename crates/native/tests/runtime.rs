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
    p.motion.shader_inputs.insert("x".into());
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
        ..Default::default()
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
