use ai_agent_sdk_core::node::skill_fs::catalog_revision;
use serde_json::Value;

#[test]
fn revision_matches_the_typescript_recording() -> Result<(), Box<dyn std::error::Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/skill-filesystem/plugin.json"
    ))?;
    let serialized = fixture
        .get("serialized")
        .and_then(Value::as_str)
        .ok_or("serialized catalog")?;
    let expected = fixture
        .pointer("/listed/revision")
        .and_then(Value::as_str)
        .ok_or("catalog revision")?;
    assert_eq!(catalog_revision(serialized), expected);
    Ok(())
}
