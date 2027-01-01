//! The program host uses the argument limits and catalog seen by a JavaScript executor.
use ai_agent_sdk::{
    Agent, Cancel,
    code_mode::{
        CodeModeBridge, CodeModeExecutor, CodeModeRequest, CodeModeRunResult, CodeModeTool, ProgramInvocation,
    },
    tool,
};
use serde_json::{Value, json};

struct Script;

fn nested(depth: usize) -> Value {
    let value = (1..depth).fold(json!(1), |value, _| Value::Array(vec![value]));
    json!({ "value": value })
}

impl CodeModeExecutor for Script {
    async fn execute(&self, request: CodeModeRequest, bridge: &mut CodeModeBridge<'_>) -> CodeModeRunResult {
        let mut replies = Vec::new();
        for args in [
            nested(64),
            nested(65),
            nested(80),
            json!({"values": vec![0; 16384]}),
            json!({"values": vec![0; 16385]}),
            json!({"tail":true}),
        ] {
            let result = bridge.call("read", args, false).await;
            replies.push(result.map_or_else(|error| json!(error.code), |value| value.value));
        }
        let tools = request
            .catalog
            .iter()
            .map(|tool| json!([tool.name(), tool.output(), tool.output_schema()]))
            .collect::<Vec<_>>();
        CodeModeRunResult::success(json!({"tools":tools,"replies":replies}))
    }
}

#[tokio::test]
async fn unsupported_output_is_visible_and_only_bounded_arguments_execute() -> Result<(), Box<dyn std::error::Error>> {
    let fixture: Value = serde_json::from_str(include_str!("program_arguments.json"))?;
    let rows = fixture
        .get("results")
        .and_then(Value::as_array)
        .ok_or("missing program results")?;
    let read = tool("read", "read", json!({"type":"object"}), |_: Value, _| async { Ok(1) })
        .output_schema(json!({"type":"object","patternProperties":{"a":{}}}));
    let program = CodeModeTool::builder(Script, 12).for_agent(["read"])?.name("search");
    let host = Agent::builder("a")
        .model("offline", "gpt-6-luna")
        .instructions("work")
        .tool(read)
        .program(program)
        .build()?
        .session()
        .program_host()?;
    let answer = host
        .run("search", ProgramInvocation::new("a", "go", Cancel::new()))
        .await?;
    let actual = answer
        .value()
        .and_then(|v| v.get("result"))
        .ok_or("program did not return a result")?;
    assert_eq!(
        actual.get("replies"),
        Some(&json!(rows.get(4..).ok_or("missing cases")?))
    );
    assert_eq!(actual.get("tools"), rows.first());
    Ok(())
}
