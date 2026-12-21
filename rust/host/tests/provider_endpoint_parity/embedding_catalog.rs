use super::{TestResult, Value, dispatch, field, json, policy_error};

#[test]
fn matches_typescript() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/parity/provider-http/embedding-catalog.json"
    ))?;
    let provider = field(&fixture, "/provider")?;
    let model = field(&fixture, "/model")?;
    let id = field(model, "/id")?;
    let missing = field(&fixture, "/missing")?;
    for (operation, input, expected) in [
        ("embedding", json!([provider, model]), "/expected/listed"),
        (
            "resolvedEmbedding",
            json!([provider, id, [model]]),
            "/expected/resolved",
        ),
        (
            "resolvedEmbedding",
            json!([provider, missing, [model]]),
            "/expected/missing",
        ),
    ] {
        let actual = dispatch(operation, &input, &mut |_, _| Ok(Value::Null)).map_err(policy_error)?;
        assert_eq!(&actual, field(&fixture, expected)?);
    }
    Ok(())
}
