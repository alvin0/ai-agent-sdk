use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortController, Value},
        node,
    },
};
use serde_json::json;
use std::error::Error;

fn field<'a>(input: &'a Value, key: &str) -> &'a Value {
    input.get(key).unwrap_or(&Value::Null)
}

#[cfg(feature = "companion-sandbox")]
#[test]
fn sandbox_environment_replays_typescript() -> Result<(), Box<dyn Error>> {
    use ai_agent_sdk::core::sandbox::node_policy;

    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/sandbox-node/environment.json"
    ))?;
    let env = field(&fixture, "env")
        .as_object()
        .ok_or("missing fixture environment")?;
    let additions = field(&fixture, "additions")
        .as_object()
        .ok_or("missing fixture additions")?;
    let names: Vec<_> = env.keys().collect();
    for (inherit, expected) in [(false, "result"), (true, "inherited")] {
        let admitted = node_policy(
            "node.filterEnv",
            &[json!(names), field(&fixture, "allow").clone(), json!(inherit)],
        )?;
        let entries = admitted
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_u64)
            .filter_map(|index| usize::try_from(index).ok())
            .filter_map(|index| names.get(index))
            .filter_map(|key| env.get(*key).map(|value| ((*key).clone(), value.clone())));
        let result: serde_json::Map<_, _> = entries.chain(additions.clone()).collect();
        assert_eq!(&json!(result), field(&fixture, expected));
    }
    Ok(())
}

#[tokio::test]
async fn mcp_node_close_replays_typescript() -> Result<(), Box<dyn Error>> {
    let cases: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/mcp-node-server/close.json"
    ))?;
    for case in cases {
        let kind = field(&case, "kind").as_str().unwrap_or_default().to_owned();
        let unsettled = u8::from(kind == "timeout");
        let abort = AbortController::new();
        if kind == "aborted" {
            abort.abort(json!("fixture"));
        }
        let host = TokioHost::new()?
            .with_callback("node.mcp.start_close", async |_, _| Ok(Value::Null))
            .with_callback("node.mcp.unsettled", async move |_, _| Ok(json!(unsettled)))
            .with_callback("node.mcp.wait_close", async move |_, _| match kind.as_str() {
                "timeout" => std::future::pending().await,
                "failed" => Ok(json!("failed")),
                _ => Ok(json!("complete")),
            });
        let actual = node::run(&host, "mcpServer.close", json!({ "timeoutMs": 10 }), &abort.signal())
            .await
            .map_err(|fault| fault.to_string())?;
        assert_eq!(field(&actual, "report"), field(&case, "result"));
    }
    Ok(())
}

#[test]
fn filesystem_skill_metadata_replays_typescript() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/skill-filesystem/metadata.json"
    ))?;
    let call = |op, input| node::policy(op, &input, &mut |_, _| Ok(Value::Null)).map_err(|error| error.to_string());
    let normalized = call("skillFs.normalize", json!({ "text": field(&fixture, "skill") }))?;
    let front = call("skillFs.frontMatter", json!({ "text": normalized, "path": "SKILL.md" }))?;
    let metadata = field(&front, "metadata");
    let implicit = call(
        "skillFs.implicit",
        json!({ "value": { "policy": { "allow_implicit_invocation": false } } }),
    )?;
    let expected = field(&fixture, "expected");
    let result = call("skillFs.shape", json!({ "fields": metadata, "implicit": implicit }))?;
    for field_name in ["id", "name", "description", "whenToUse", "invocation"] {
        assert_eq!(field(&result, field_name), field(expected, field_name));
    }
    assert_eq!(metadata, field(expected, "metadata"));
    assert_eq!(field(&front, "body"), field(expected, "instructions"));
    Ok(())
}
