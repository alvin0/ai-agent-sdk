#![cfg(feature = "companion-sandbox")]

use ai_agent_sdk_core::sandbox;
use serde_json::{Value, json};
use std::{cmp::Ordering, error::Error};

const PORTABLE: &str = include_str!("../../../tests/fixtures/parity/sandbox/portable.json");
const APPROVAL: &str = include_str!("../../../tests/fixtures/parity/sandbox/approval.json");
const FENCE: &str = include_str!("../../../tests/fixtures/parity/sandbox/fence.json");
const COLLATION: &str = include_str!("../../../tests/fixtures/parity/sandbox/collation.json");

fn collator(pair: &str, groups: &[Value]) -> Ordering {
    let Ok(Value::Array(pair)) = sandbox::parse_json(pair) else {
        return Ordering::Equal;
    };
    let [Value::String(left), Value::String(right)] = pair.as_slice() else {
        return Ordering::Equal;
    };
    let rank = |key: &String| {
        groups.iter().position(|group| {
            group
                .as_array()
                .is_some_and(|values| values.iter().any(|value| value == key.as_str()))
        })
    };
    match (rank(left), rank(right)) {
        (Some(left), Some(right)) => left.cmp(&right),
        _ => left.cmp(right),
    }
}

fn run(op: &str, args: &Value, groups: &[Value]) -> Result<Value, serde_json::Error> {
    sandbox::parse_json(&sandbox::call(op, &sandbox::transport_json(args), |pair| {
        collator(pair, groups)
    }))
}

#[test]
fn replays_portable_sandbox_operations() -> Result<(), Box<dyn Error>> {
    let cases = sandbox::parse_json(PORTABLE)?;
    let collation = sandbox::parse_json(COLLATION)?;
    let groups = collation.as_array().ok_or("missing collation groups")?;
    for case in cases.as_array().ok_or("missing portable cases")? {
        let op = case.get("op").and_then(Value::as_str).ok_or("missing operation")?;
        let args = case.get("args").ok_or("missing arguments")?;
        let result = run(op, args, groups)?;
        if let Some(error) = case.get("error") {
            assert_eq!(result.get("error"), error.get("message"), "{op} {args}");
        } else {
            let actual = result.get("value").ok_or_else(|| format!("{op} {args}: {result}"))?;
            let actual = if op == "splitCommands" {
                actual.get("commands").ok_or("missing commands")?
            } else {
                actual
            };
            assert_eq!(Some(actual), case.get("result"), "{op} {args}");
        }
    }
    Ok(())
}

#[test]
fn replays_approval_consumption() -> Result<(), Box<dyn Error>> {
    let cases = sandbox::parse_json(APPROVAL)?;
    for case in cases.as_array().ok_or("missing approval cases")? {
        let grant = case.get("grant").ok_or("missing grant")?;
        let times = case
            .get("times")
            .and_then(Value::as_array)
            .ok_or("missing clock values")?;
        let mut spent = false;
        let mut results = Vec::new();
        for now in times {
            let result = run(
                "approval",
                &json!([true, grant.get("expiresAt"), now, spent, grant.get("scope")]),
                &[],
            )?;
            if result.get("value") == Some(&Value::Bool(true)) {
                spent = true;
            }
            let actual = result.get("error").map_or_else(
                || json!({ "spent": spent }),
                |error| json!({ "spent": spent, "error": error }),
            );
            results.push(actual);
        }
        assert_eq!(case.get("results"), Some(&json!(results)));
    }
    Ok(())
}

fn canonical(path: &Value, files: &Value) -> Result<Value, Box<dyn Error>> {
    let mut result = run("canonicalStart", &json!([path]), &[])?;
    loop {
        let state = result.get("value").ok_or("missing canonical state")?;
        let path = state.get("path").ok_or("missing resolver path")?;
        let file = files.get(path.as_str().ok_or("invalid resolver path")?);
        let reply = match state.get("kind").and_then(Value::as_str) {
            Some("done") => return Ok(path.clone()),
            Some("exists") => json!(file.is_some()),
            Some("readLink") => json!(file.and_then(|file| file.get("link"))),
            Some("realpath") => json!(file.and_then(|file| file.get("real"))),
            _ => return Err("invalid canonical state".into()),
        };
        result = run("canonicalAdvance", &json!([state, reply]), &[])?;
    }
}

#[test]
fn replays_fence_with_scripted_resolver() -> Result<(), Box<dyn Error>> {
    let fixture = sandbox::parse_json(FENCE)?;
    let policy = fixture.get("policy").ok_or("missing fence policy")?;
    let files = fixture.get("files").ok_or("missing resolver replies")?;
    let plan = run("grantLayers", &json!([policy]), &[])?;
    let mut layers = plan
        .get("value")
        .and_then(Value::as_array)
        .ok_or("missing layers")?
        .clone();
    for layer in &mut layers {
        let fields = layer.as_object_mut().ok_or("invalid layer")?;
        let path = canonical(fields.get("path").ok_or("missing layer path")?, files)?;
        fields.insert("path".into(), path);
    }

    for case in fixture
        .get("cases")
        .and_then(Value::as_array)
        .ok_or("missing fence cases")?
    {
        let target = canonical(case.get("path").ok_or("missing target")?, files)?;
        let file = files.get(target.as_str().ok_or("invalid canonical target")?);
        let alias = || {
            run("fenceAliased", &json!([file.and_then(|file| file.get("count"))]), &[])
                .map(|result| result.get("value") == Some(&Value::Bool(true)))
        };
        let op = case
            .get("op")
            .and_then(Value::as_str)
            .ok_or("missing fence operation")?;
        let allowed = if op == "isAliased" {
            alias()?
        } else {
            let want = if op == "isReadable" { "read" } else { "write" };
            let result = run(
                "fenceAccess",
                &json!([target, layers, policy.get("baseline"), want, false]),
                &[],
            )?;
            match result.get("value").and_then(Value::as_str) {
                Some("allow") => true,
                Some("deny") => false,
                Some("check-alias") => !alias()?,
                _ => return Err("invalid fence result".into()),
            }
        };
        assert_eq!(case.get("result"), Some(&json!(allowed)), "{case}");
    }
    Ok(())
}
