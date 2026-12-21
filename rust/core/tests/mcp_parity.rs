#![cfg(feature = "companion-mcp")]

use ai_agent_sdk_core::mcp::{catalog_plan, dispatch};
use serde_json::{Value, json};
use std::{collections::HashMap, io};

#[test]
fn replays_typescript_mcp_client() -> Result<(), Box<dyn std::error::Error>> {
    let cases: Vec<Value> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/mcp/client.json"))?;
    for case in cases {
        let operation = case
            .get("operation")
            .and_then(Value::as_str)
            .ok_or_else(|| io::Error::other("missing operation"))?;
        let input = case
            .get("input")
            .cloned()
            .ok_or_else(|| io::Error::other("missing input"))?;
        let reply = if operation == "catalogSelection" {
            Ok(replay_selection(&input)?)
        } else {
            dispatch(operation, input)
        };
        let actual = match reply {
            Ok(value) => json!({"ok": value}),
            Err(value) => json!({"error": value}),
        };
        assert_eq!(Some(&actual), case.get("expected"), "{operation}");
    }
    Ok(())
}

fn replay_selection(input: &Value) -> Result<Value, Box<dyn std::error::Error>> {
    let names = input
        .get("names")
        .and_then(Value::as_array)
        .ok_or_else(|| io::Error::other("missing names"))?;
    let allow = input.pointer("/filter/allow").and_then(Value::as_array);
    let deny = input.pointer("/filter/deny").and_then(Value::as_array);
    let mut words = vec![
        allow.map_or(Ok(u32::MAX), |values| u32::try_from(values.len()))?,
        deny.map_or(Ok(0), |values| u32::try_from(values.len()))?,
    ];
    let mut ids = HashMap::new();
    for name in allow
        .into_iter()
        .flatten()
        .chain(deny.into_iter().flatten())
        .chain(names)
    {
        let name = name.as_str().ok_or_else(|| io::Error::other("invalid name"))?;
        let id = u32::try_from(ids.len())?;
        words.push(*ids.entry(name).or_insert(id));
    }
    let chosen = catalog_plan(&words)?
        .into_iter()
        .filter_map(|index| usize::try_from(index).ok().and_then(|index| names.get(index)))
        .cloned()
        .collect();
    Ok(Value::Array(chosen))
}

#[test]
fn replays_the_original_server_http_limit_response() -> Result<(), Box<dyn std::error::Error>> {
    let cases: Vec<Value> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/mcp/server.json"))?;
    for case in cases {
        if case.pointer("/expected/status").and_then(Value::as_u64) != Some(413) {
            continue;
        }
        let bytes = case
            .get("body")
            .and_then(Value::as_str)
            .ok_or_else(|| io::Error::other("missing body"))?
            .len();
        assert_eq!(
            dispatch("serverRequestFits", json!({"bytes": bytes, "limit": 256})),
            Ok(json!(false))
        );
        let expected = case
            .pointer("/expected/body")
            .and_then(Value::as_str)
            .ok_or_else(|| io::Error::other("missing response"))?;
        assert_eq!(
            dispatch("serverHttpFailure", json!({})).map(|value| value.to_string()),
            Ok(expected.into())
        );
    }
    Ok(())
}

#[test]
fn replays_typescript_authorization_transitions() -> Result<(), Box<dyn std::error::Error>> {
    let cases: Vec<Value> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/mcp/auth.json"))?;
    for case in cases {
        let outcome = dispatch("unauthorized", case.get("input").cloned().unwrap_or_default());
        assert_eq!(outcome.as_ref().ok(), case.get("expected"));
    }
    Ok(())
}

#[derive(serde::Deserialize)]
struct Utf16Fixture {
    operation: String,
    input: String,
    expected: String,
}

#[test]
fn replays_isolated_utf16_units_and_private_use_characters() -> Result<(), Box<dyn std::error::Error>> {
    let records: Vec<Utf16Fixture> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/mcp/utf16.json"))?;
    for record in records {
        assert_eq!(
            ai_agent_sdk_core::mcp::dispatch_json(&record.operation, &record.input)?,
            record.expected,
        );
    }
    Ok(())
}

#[test]
fn preserves_utf16_through_remote_tool_effects() -> Result<(), Box<dyn std::error::Error>> {
    use ai_agent_sdk_core::{io::bridge::SyncEffects, mcp::task};
    let sync = SyncEffects::from_dispatch(|_, _| Ok("0".into()), |length| Ok(vec![0; length]));
    let mut task = task("remoteTool", r#"{"maxBytes":4096}"#, sync)?;
    let fetch = task
        .poll()
        .ops
        .into_iter()
        .next()
        .ok_or_else(|| io::Error::other("missing tool call"))?;
    task.complete_json_text(fetch.id, r#"{"bytes":32}"#)?;
    let read = task
        .poll()
        .ops
        .into_iter()
        .next()
        .ok_or_else(|| io::Error::other("missing result read"))?;
    task.complete_json_text(read.id, r#"{"result":{"content":[{"type":"text","text":"\ud800"}]}}"#)?;
    assert_eq!(
        task.poll_json()?,
        r#"{"ops":[],"done":{"Ok":{"result":{"content":[{"type":"text","text":"\ud800"}]}}}}"#,
    );
    Ok(())
}
