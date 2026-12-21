use ai_agent_sdk_core::{composition, memory};
use serde_json::{Value, json};
use std::error::Error;

fn recording() -> serde_json::Result<Value> {
    serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/memory-identity.json"
    ))
}

#[test]
fn replays_recorded_memory_store_keys() -> Result<(), Box<dyn Error>> {
    let fixture = recording()?;
    let cases = fixture
        .get("keys")
        .and_then(Value::as_array)
        .ok_or("memory key cases missing")?;
    assert!(!cases.is_empty());
    for case in cases {
        let scope = case.get("scope").ok_or("memory scope missing")?;
        let result = memory::dispatch_config("key", &Value::Null, &mut |effect, _| {
            Ok(match effect {
                "scopeKind" => scope.get("kind").cloned().unwrap_or_default(),
                "fixedKey" => scope.get("key").cloned().unwrap_or_default(),
                "namespace" => scope.get("namespace").cloned().unwrap_or_default(),
                "agent" | "conversation" => {
                    let value = case.get(effect).and_then(Value::as_str).unwrap_or_default();
                    json!([value, value.len()])
                }
                _ => return Err(json!("unexpected memory key effect")),
            })
        });
        match result {
            Ok(result) => {
                let key = result.as_str().map_or_else(|| result.to_string(), str::to_owned);
                assert_eq!(Some(key.as_str()), case.get("result").and_then(Value::as_str));
            }
            Err(fault) => assert_eq!(Some(&fault), case.get("error")),
        }
    }
    Ok(())
}

#[test]
fn replays_recorded_memory_resume_validation() -> Result<(), Box<dyn Error>> {
    let fixture = recording()?;
    let cases = fixture
        .get("resume")
        .and_then(Value::as_array)
        .ok_or("memory resume cases missing")?;
    assert!(!cases.is_empty());
    for case in cases {
        let mut facts = serde_json::Map::new();
        for key in ["id", "binding", "accessor"] {
            if let Some(value) = case.get(key) {
                facts.insert(key.into(), value.clone());
            }
        }
        let result = composition::dispatch("memoryResume", &Value::Object(facts), &mut |_, _| {
            Err(json!("unexpected memory resume effect"))
        });
        match result {
            Ok(_) => assert_eq!(case.get("result"), Some(&Value::Bool(true))),
            Err(fault) => {
                let error = case.get("error").ok_or("expected memory resume error missing")?;
                assert_eq!(fault.get("code"), error.get("code"));
                assert_eq!(fault.get("message"), error.get("message"));
            }
        }
    }
    Ok(())
}
