use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortController, Value},
        node,
    },
};
use serde_json::json;
use std::{cell::RefCell, error::Error, rc::Rc};

fn field<'a>(input: &'a Value, key: &str) -> &'a Value {
    input.get(key).unwrap_or(&Value::Null)
}

fn policy(operation: &str, input: &Value) -> Result<Value, Value> {
    node::policy(operation, input, &mut |_, _| Ok(Value::Null))
}

#[tokio::test]
async fn cli_recording_replays_through_tokio_host() -> Result<(), Box<dyn Error>> {
    let cases: Vec<Value> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/auth-node/cli.json"))?;
    for case in cases {
        let result = replay_cli(&case).await?;
        assert_eq!(
            result,
            json!([field(&case, "code"), field(&case, "stdout"), field(&case, "stderr")])
        );
    }
    Ok(())
}

async fn replay_cli(case: &Value) -> Result<Value, Box<dyn Error>> {
    let provider = field(case, "provider");
    let flags = match policy("auth.cli.flags", case) {
        Ok(flags) => flags,
        Err(error) => return report_cli_failure(provider, &error),
    };
    let output = Rc::new(RefCell::new(String::new()));
    let recorded = Rc::clone(&output);
    let host = TokioHost::new()?
        .with_callback("node.cli.configure", async |_, _| Ok(json!("{file}")))
        .with_callback("node.cli.read", async |location, _| Ok(json!({ "location": location })))
        .with_callback("node.cli.print", async move |value, _| {
            recorded.borrow_mut().push_str(value.as_str().unwrap_or_default());
            Ok(Value::Null)
        });
    let code = node::run(
        &host,
        "auth.cli.run",
        json!({ "provider": provider, "flags": flags }),
        &AbortController::new().signal(),
    )
    .await
    .map_err(|error| error.to_string())?;
    Ok(json!([code, output.borrow().as_str(), ""]))
}

fn report_cli_failure(provider: &Value, error: &Value) -> Result<Value, Box<dyn Error>> {
    let message = policy(
        "auth.cli.failure",
        &json!({ "provider": provider, "message": field(error, "message") }),
    )
    .map_err(|error| error.to_string())?;
    if provider == "antigravity" {
        Ok(json!([1, "", message]))
    } else {
        Ok(json!([1, message, ""]))
    }
}

#[tokio::test]
async fn skill_bundle_replays_through_tokio_files() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/skill-filesystem/bundle.json"
    ))?;
    let root = std::env::temp_dir().join(format!("sdk-skill-fs-parity-{}", std::process::id()));
    let directory = root.join("offline");
    let resources = directory.join("references");
    tokio::fs::create_dir_all(&resources).await?;
    let result = replay_skill(&root, &fixture).await;
    tokio::fs::remove_dir_all(root).await?;
    result
}

async fn replay_skill(root: &std::path::Path, fixture: &Value) -> Result<(), Box<dyn Error>> {
    let directory = root.join("offline");
    for (path, field_name) in [("SKILL.md", "skill"), ("references/outline.md", "resource")] {
        tokio::fs::write(
            directory.join(path),
            field(fixture, field_name).as_str().ok_or("missing file fixture")?,
        )
        .await?;
    }
    let events = Rc::new(RefCell::new(Vec::new()));
    let observed = Rc::clone(&events);
    let base = root.canonicalize()?;
    let host = TokioHost::new()?.with_callback("node.skill.io", async move |mut event, _| {
        let path = field(&event, "path").as_str().unwrap_or_default();
        let path = std::path::Path::new(path)
            .strip_prefix(&base)
            .map(std::path::Path::to_path_buf);
        if let (Ok(path), Some(object)) = (path, event.as_object_mut()) {
            object.insert("path".into(), json!(path.to_string_lossy().replace('\\', "/")));
        }
        observed.borrow_mut().push(event);
        Ok(Value::Null)
    });
    let signal = AbortController::new().signal();
    let config = policy("skillFs.config", &Value::Null).map_err(|error| error.to_string())?;
    let list = node::run(
        &host,
        "skillFs.list",
        json!({ "config": config, "options": { "roots": [root] } }),
        &signal,
    )
    .await
    .map_err(|error| error.to_string())?;
    let candidate = list
        .as_array()
        .and_then(|rows| rows.first())
        .ok_or("missing discovered skill")?;
    let loaded = node::run(&host, "skillFs.load", candidate.clone(), &signal)
        .await
        .map_err(|error| error.to_string())?;
    let mut request = candidate.as_object().cloned().ok_or("missing skill object")?;
    request.insert("resource".into(), json!("references/outline.md"));
    let text = node::run(&host, "skillFs.resource", Value::Object(request), &signal)
        .await
        .map_err(|error| error.to_string())?;
    assert_eq!(
        &json!({
            "id": field(candidate, "id"), "source": field(candidate, "source"),
            "resourceManifest": field(&loaded, "resourceManifest"), "text": text, "events": events.borrow().as_slice(),
        }),
        field(fixture, "expected")
    );
    Ok(())
}

#[test]
fn http2_request_headers_replay_typescript() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/auth-node/http2-request.json"
    ))?;
    let request = field(&fixture, "fields");
    let path = field(request, "url").as_str().ok_or("missing request URL")?;
    let path = reqwest::Url::parse(path)?;
    let path = format!("{}?{}", path.path(), path.query().unwrap_or_default());
    let actual = policy(
        "auth.http2.requestHeaders",
        &json!({ "path": path, "method": field(request, "method"), "headers": field(request, "headers"),
            "bytes": field(request, "bytes") }),
    )
    .map_err(|error| error.to_string())?;
    assert_eq!(&actual, field(&fixture, "headers"));
    Ok(())
}

#[test]
fn hook_settings_replay_typescript() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/hooks-node/settings.json"))?;
    let mut diagnostics = Vec::new();
    let rows = node::policy(
        "hooks.settings",
        &json!({ "files": ["fixture.json"], "events": ["PreToolUse"] }),
        &mut |operation, input| match operation {
            "resolve" => Ok(json!("fixture.json")),
            "read" => Ok(json!(field(&fixture, "input").to_string())),
            "diagnostic" => {
                diagnostics.push(input);
                Ok(Value::Null)
            }
            _ => Err(json!({ "message": format!("unexpected effect {operation}") })),
        },
    )
    .map_err(|error| error.to_string())?;
    let expected = field(field(&fixture, "expected"), "PreToolUse")
        .as_array()
        .ok_or("missing expected registrations")?;
    let actual = rows.as_array().ok_or("missing hook settings registrations")?;
    assert_eq!(actual.len(), expected.len());
    for (row, expected) in actual.iter().zip(expected) {
        let common = field(row, "common");
        for name in ["matcher", "async", "onFailure"] {
            assert_eq!(field(common, name), field(expected, name));
        }
        assert_eq!(
            field(common, "timeoutMs").as_f64(),
            field(expected, "timeoutMs").as_f64()
        );
    }
    assert_eq!(json!(diagnostics), *field(&fixture, "diagnostics"));
    Ok(())
}

#[cfg(feature = "companion-sandbox")]
#[test]
fn sandbox_cpu_formats_replay_typescript() -> Result<(), Box<dyn Error>> {
    use ai_agent_sdk::core::sandbox::node_policy;
    let fixture: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/sandbox-node/process.json"))?;
    for row in field(&fixture, "cpu").as_array().into_iter().flatten() {
        let actual = node_policy("node.cpuTime", &[field(row, "input").clone()])?;
        assert_eq!(actual.as_f64(), field(row, "output").as_f64());
    }
    Ok(())
}

#[test]
fn mcp_request_id_reuse_replays_typescript() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/mcp-node-server/transport.json"
    ))?;
    let mut pending = json!([]);
    let mut result = Vec::new();
    for operation in ["receive", "receive", "finish"] {
        let next = policy(
            "mcpServer.step",
            &json!({ "operation": operation, "key": "number:11", "pending": pending, "status": "success" }),
        )
        .map_err(|error| error.to_string())?;
        pending = field(&next, "pending").clone();
        for action in field(&next, "actions").as_array().into_iter().flatten() {
            result.extend(mcp_records(action)?);
        }
    }
    assert_eq!(
        result,
        field(&fixture, "result")
            .as_array()
            .ok_or("missing evidence fixture")?
            .as_slice()
    );
    assert_eq!(
        json!(pending.as_array().map_or(0, Vec::len)),
        *field(&fixture, "active")
    );
    Ok(())
}

fn mcp_records(action: &Value) -> Result<Vec<Value>, Box<dyn Error>> {
    let status = field(action, "status");
    let (kinds, terminal) = if status == "start" {
        (["logical-start", "attempt-start"], false)
    } else {
        (["attempt-terminal", "logical-terminal"], true)
    };
    let mut events = Vec::new();
    for kind in kinds {
        let mut args = serde_json::Map::new();
        args.insert("kind".into(), json!(kind));
        args.insert("operation".into(), json!("request"));
        if kind.starts_with("attempt-") {
            args.insert("attemptNumber".into(), json!(1));
        }
        if terminal {
            args.insert("status".into(), status.clone());
        }
        if let Some(code) = action.get("code") {
            args.insert("code".into(), code.clone());
        }
        let event = policy("mcpServer.evidence", &Value::Object(args)).map_err(|error| error.to_string())?;
        let mut fields = field(&event, "fields")
            .as_object()
            .cloned()
            .ok_or("missing evidence fields")?;
        fields.remove("operationId");
        fields.remove("durationMs");
        fields.insert("message".into(), field(&event, "message").clone());
        events.push(Value::Object(fields));
    }
    Ok(events)
}
