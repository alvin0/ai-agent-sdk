use ai_agent_sdk_core::composition::dispatch;
use serde_json::{Value, json};
use std::error::Error;

#[test]
fn replays_recorded_credential_definition_effects() -> Result<(), Box<dyn Error>> {
    let cases: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/credential-definition.json"
    ))?;
    assert!(!cases.is_empty());
    for case in cases {
        let fields = case.get("fields").ok_or("credential fields are missing")?;
        let outcome = case.get("outcome").ok_or("credential outcome is missing")?;
        let operation = if case.get("kind").and_then(Value::as_str) == Some("source") {
            "credentialSourceDefinition"
        } else {
            "credentialStoreDefinition"
        };
        let mut observed = Vec::new();
        let result = dispatch(operation, &Value::Null, &mut |effect, input| match effect {
            "object" => Ok(Value::Null),
            "field" => {
                let key = input.as_str().unwrap_or_default();
                observed.push(json!([effect, key]));
                fields.get(key).cloned().ok_or(Value::Null)
            }
            "method" => {
                observed.push(json!([effect, input]));
                if case.get("throws") == Some(&input) {
                    Err(Value::Null)
                } else {
                    Ok(Value::Null)
                }
            }
            _ => Err(json!("unexpected host effect")),
        });
        assert_eq!(case.get("trace"), Some(&json!(observed)));
        match result {
            Ok(definition) => {
                for key in ["kind", "id", "label", "apiVersion"] {
                    assert_eq!(definition.get(key), outcome.get(key), "{key}");
                }
            }
            Err(fault) => assert_eq!(&fault, outcome),
        }
    }
    Ok(())
}
