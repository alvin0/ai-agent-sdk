use ai_agent_sdk::core::{agent_policy, leaf};
use serde::Deserialize;
use serde_json::Value;
use std::error::Error;

#[derive(Deserialize)]
struct Recording {
    input: Value,
    expected: Value,
    calls: Vec<Call>,
}

#[derive(Deserialize)]
struct Call {
    kind: String,
    operation: String,
    input: Value,
    effects: Vec<Effect>,
    output: Value,
}

#[derive(Deserialize)]
struct Effect {
    name: String,
    payload: Value,
    reply: Value,
}

#[test]
fn replays_portable_core_internal_policy_transcripts() -> Result<(), Box<dyn Error>> {
    let fixtures = include_str!("../../../tests/fixtures/parity/core-internal/typescript.json");
    let cases: Vec<Recording> = serde_json::from_str(fixtures)?;
    // JSON snapshots walk live JS values and are TypeScript-owned.
    let rust_owned = |call: &&Call| {
        !matches!(
            call.operation.as_str(),
            "isJsonValue" | "jsonSnapshot" | "jsonSnapshotObject"
        )
    };
    for (case, call) in cases
        .iter()
        .flat_map(|case| case.calls.iter().filter(rust_owned).map(move |call| (case, call)))
    {
        // Session routing now consumes one typed request, with no read effects.
        if call.operation == "sessionModel" {
            replay_session_model(case)?;
            continue;
        }
        let operation = &call.operation;
        let input = call.input.to_string();
        let mut effects = call.effects.iter();
        let dispatch = |name: &str, payload: String| {
            let expected = effects.next().ok_or_else(|| format!("unexpected effect {name}"))?;
            let payload: Value = serde_json::from_str(&payload).map_err(|error| error.to_string())?;
            assert_eq!(expected.name, name, "{operation}");
            assert_eq!(expected.payload, payload, "{operation} {name}");
            Ok(expected.reply.to_string())
        };
        let output = match call.kind.as_str() {
            "agentPolicy" => agent_policy::binding(operation, &input, dispatch)?,
            "leafPolicy" => leaf::binding(operation, &input, dispatch)?,
            _ => return Err("unknown policy".into()),
        };
        assert!(effects.next().is_none(), "{operation} skipped an effect");
        assert_eq!(call.output, serde_json::from_str::<Value>(&output)?, "{operation}");
    }
    Ok(())
}

fn replay_session_model(case: &Recording) -> Result<(), Box<dyn Error>> {
    let definition = case.input.get(0).ok_or("missing definition")?;
    let runtime = case.input.get(1);
    let base = runtime.unwrap_or(definition);
    let invocation = case.input.get(2).unwrap_or(&Value::Null);
    let route = invocation.get("model");
    let request = serde_json::json!({
        "route":route,
        "maxTokens":invocation.get("maxTokens").is_some_and(|v| !v.is_null()),
    });
    let name = |key: &str| base.get(key).and_then(Value::as_str).ok_or("missing model route");
    let flags =
        ai_agent_sdk::core::run_engine::call_config_projection(name("provider")?, name("model")?, &request.to_string())
            .map_err(|fault| format!("projection failed: {fault:?}"))?;
    let mut output = serde_json::Map::new();
    for key in ["provider", "model"] {
        let value = route
            .and_then(|r| r.get(key))
            .filter(|v| !v.is_null())
            .or_else(|| base.get(key));
        output.insert(key.into(), value.ok_or("missing route")?.clone());
    }
    let tokens = match flags & 3 {
        0 => None,
        1 => base.get("maxTokens"),
        2 => invocation.get("maxTokens"),
        _ => return Err("invalid token source".into()),
    };
    let effort = base.get(if runtime.is_some() { "reasoningEffort" } else { "effort" });
    for (key, field) in [
        ("maxTokens", tokens.filter(|v| !v.is_null())),
        ("reasoningEffort", effort.filter(|v| flags & 4 != 0 && !v.is_null())),
        ("contextWindow", definition.get("contextWindow")),
        ("inputModalities", definition.get("inputModalities")),
    ] {
        if let Some(value) = field {
            output.insert(key.into(), value.clone());
        }
    }
    assert_eq!(case.expected, serde_json::json!({"value":output}));
    Ok(())
}
