use super::*;
#[test]
fn an_unresolved_guard_cannot_hide_a_conflict_or_commit_partial_rows() {
    let text = r#"[material.A]
inputs.ps-t5=[{when='unknown',value=false},{when='known',value='Ink.dds'},{when='known',value=false}]"#;
    let intent = Intent::read(text);
    let mut faults = Vec::new();
    let result = bindings(
        &intent,
        Table {
            owner: intent.materials[0].table,
            scope: Scope::Material,
            parameter_rows: NATIVE_PARAMETER_ROWS,
        },
        |_| None,
        |at| Ok((intent.string(at).as_deref() == Some("known")).then(Condition::always)),
        |_, _| {},
        |_, code, _| faults.push(code),
    );
    assert!(result.inputs.is_empty());
    assert_eq!(faults, ["ROWS001"]);
}
