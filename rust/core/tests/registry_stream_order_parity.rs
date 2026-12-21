use ai_agent_sdk_core::runtime::registry::stream_middleware;
use serde_json::{Value, json};
use std::error::Error;

#[test]
fn replays_recorded_registry_middleware_order() -> Result<(), Box<dyn Error>> {
    let cases: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/runtime/registry-stream-order.json"
    ))?;
    assert!(!cases.is_empty());
    for case in cases {
        let failure = case.get("failure") == Some(&Value::Bool(true));
        let mut trace = vec!["chain".to_owned()];
        let result = stream_middleware(&mut |event, payload| match event {
            "length" => {
                trace.push("length".to_owned());
                Ok(json!(3))
            }
            "wrap" => {
                trace.push(payload.to_string());
                Ok(Value::Null)
            }
            "open" => {
                trace.push("outer".to_owned());
                if failure {
                    Err(json!({"handle": 0}))
                } else {
                    trace.push("inner".to_owned());
                    Ok(json!([{"type":"text-delta", "index":0, "text":"fixture"}]))
                }
            }
            _ => Err(json!("unknown middleware effect")),
        });
        assert_eq!(case.get("trace"), Some(&json!(trace)));
        match result {
            Ok(stream) => assert_eq!(case.get("result"), Some(&stream)),
            Err(error) => {
                assert_eq!(error, json!({"handle": 0}));
                assert_eq!(case.pointer("/result/sameError"), Some(&Value::Bool(true)));
            }
        }
    }
    Ok(())
}
