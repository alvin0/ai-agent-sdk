use ai_agent_sdk_core::{
    model_limits::{
        default_output,
        metadata::{MetadataFact, MetadataValidation, validate},
        token_limit_exceeded,
    },
    runtime::policy::decide,
};
use serde_json::Value;
use std::{convert::Infallible, error::Error, io};

#[test]
fn replays_model_metadata_policy() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/runtime/model-metadata-js-glue.json"
    ))?;
    let cases = fixture
        .get("defaultCases")
        .and_then(Value::as_array)
        .ok_or_else(|| io::Error::other("missing output limit cases"))?;
    for case in cases {
        let numeric = |key| case.get(key).and_then(Value::as_f64).unwrap_or(f64::INFINITY);
        let cap = default_output(numeric("value"), numeric("ceiling"), numeric("context"));
        let expected = numeric("cap");
        assert_eq!(cap, expected);
    }
    assert!(token_limit_exceeded(65.0, 64.0, false));
    assert!(token_limit_exceeded(42.0, 42.0, true));
    assert_eq!(
        fixture.pointer("/excessiveContext/code").and_then(Value::as_str),
        Some("INVALID_MODEL_INFO")
    );
    assert_eq!(
        fixture.pointer("/closedContext/code").and_then(Value::as_str),
        Some("OUTPUT_TOKEN_LIMIT_EXCEEDED")
    );
    let invalid = validate(|fact| {
        Ok::<_, Infallible>(match fact {
            MetadataFact::ProviderMatches
            | MetadataFact::IdMatches
            | MetadataFact::NameIsString
            | MetadataFact::HasContext
            | MetadataFact::HasContextMaximum
            | MetadataFact::ContextWindowAboveMaximum => 1.0,
            MetadataFact::ContextWindow | MetadataFact::CurrentContextWindow => 42.0,
            MetadataFact::ContextMaximum => 41.0,
            MetadataFact::ContextDefault | MetadataFact::StandardPriceInputTokens => f64::NEG_INFINITY,
            _ => 0.0,
        })
    })?;
    assert_eq!(invalid, MetadataValidation::ContextCeiling);
    assert_eq!(
        fixture.pointer("/invalidContext/message").and_then(Value::as_str),
        Some("route \"route\" resolved model \"model\" with contextWindow above maxContextWindow")
    );
    assert_catalog_limit(&fixture)
}

fn assert_catalog_limit(fixture: &Value) -> Result<(), Box<dyn Error>> {
    let catalog_size = serde_json::to_string(
        &fixture
            .pointer("/catalog/value/models")
            .ok_or_else(|| io::Error::other("missing catalog models"))?,
    )?
    .len();
    let over_limit = decide(1, |fact| {
        Ok::<_, Infallible>(match fact {
            0 => 1,
            1 => 0,
            _ => u32::from(catalog_size > 1),
        })
    })?;
    assert_eq!(over_limit, 2);
    assert_eq!(
        fixture.pointer("/byteLimit/code").and_then(Value::as_str),
        Some("INVALID_CATALOG")
    );
    Ok(())
}
