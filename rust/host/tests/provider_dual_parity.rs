use ai_agent_sdk::core::provider_http::policy::dispatch;
use serde_json::{Value, json};
use std::{error::Error, io};

#[test]
fn replays_recorded_dual_protocol_dispatch() -> Result<(), Box<dyn Error>> {
    let archived: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/copilot/dual-protocol.json"
    ))?;
    let dialect = json!({
        "sampling": true, "maxOutputTokens": true, "structuredOutputs": true, "tools": true,
        "store": false, "include": ["reasoning.encrypted_content"], "reasoningSummary": "none",
        "streamUsage": true, "systemRole": "system", "parallelToolCalls": false, "reasoningFormat": false,
    });
    let mut trace = Vec::new();
    for (model, endpoint) in [("responses", "responses"), ("chat", "chat-completions")] {
        for (operation, capture) in [("endpointPath", "path"), ("serialize", "body")] {
            replay_dispatch((model, endpoint), (operation, capture), &dialect, &mut trace)?;
        }
    }
    let recorded_dispatch = archived.as_array().into_iter().flatten().skip(1).collect::<Vec<_>>();
    assert_eq!(trace.iter().collect::<Vec<_>>(), recorded_dispatch);
    Ok(())
}

fn replay_dispatch(
    (model, endpoint): (&str, &str),
    (operation, capture): (&str, &str),
    dialect: &Value,
    trace: &mut Vec<Value>,
) -> Result<(), Box<dyn Error>> {
    dispatch("copilot:dualDispatch", &json!(operation), &mut |effect, payload| {
        Ok(match effect {
            "decide" | "endpoint" => json!(endpoint),
            "report" => {
                trace.push(json!({ "model": model, "endpoint": endpoint, "protocolId": model, "source": "default" }));
                Value::Null
            }
            "projection" => dialect.clone(),
            "invoke" => {
                trace.push(invoke_record(&payload, model, capture));
                Value::Null
            }
            _ => Value::Null,
        })
    })
    .map_err(|error| io::Error::other(format!("{error:?}")))?;
    Ok(())
}

fn invoke_record(payload: &Value, model: &str, capture: &str) -> Value {
    let mut fields = if model == "responses" {
        serde_json::Map::from_iter([("messagePhase".into(), json!(false))])
    } else {
        serde_json::Map::from_iter([("path".into(), json!("/chat")), ("seed".into(), json!(true))])
    };
    if let Some(projection) = payload.get(2).and_then(Value::as_object) {
        fields.extend(projection.clone());
    }
    json!([model, capture, fields])
}
