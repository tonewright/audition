use audition::{Checker, Target};

#[test]
fn constructed_targets_match_the_schema_and_validate_at_the_boundary() {
    let mut target = Target::new("sample", "Dancer", "1.0");
    let text = "schema=1\ngame='sample'\nobject='Dancer'\nruntime='1.0'\n";
    assert_eq!(
        serde_json::to_value(&target).unwrap(),
        serde_json::to_value(Target::from_toml(text).unwrap()).unwrap()
    );
    assert!(target.selectors.is_none());
    target.parameter_rows = Some(0);
    assert_eq!(
        Checker::new().with_target(target).err().unwrap(),
        Target::from_toml(&format!("{text}parameter_rows=0")).unwrap_err()
    );
    assert!(
        Checker::new()
            .with_target(Target::new(" ", "Dancer", "1.0"))
            .is_err()
    );
    assert!(Target::from_toml(&text.replace("schema=1", "schema=2")).is_err());
    assert!(Target::from_toml(&format!("{text}unknown=true")).is_err());
}
