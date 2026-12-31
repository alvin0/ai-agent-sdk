//! Source changes must not leave a stale child grant or a model-visible tool.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, ModelRequest, ToolSourceSnapshot,
    code_mode::{CodeModeBridge, CodeModeExecutor, CodeModeRequest, CodeModeRunResult, CodeModeTool, ProgramSelector},
    model_stream, tool,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test = Result<(), Box<dyn std::error::Error>>;
type Log = Arc<Mutex<Vec<Value>>>;

struct Executor(Log);

impl CodeModeExecutor for Executor {
    async fn execute(&self, request: CodeModeRequest, bridge: &mut CodeModeBridge<'_>) -> CodeModeRunResult {
        let result = bridge.call("read", json!({}), false).await;
        let names = request.catalog.iter().map(|t| t.name()).collect::<Vec<_>>();
        if let Ok(mut rows) = self.0.lock() {
            rows.push(json!([names, result.map_or_else(|e| json!(e.code), |r| r.value)]));
        }
        CodeModeRunResult::success(json!("ok"))
    }
}

fn source(revision: &str, name: &str) -> ToolSourceSnapshot {
    ToolSourceSnapshot::new("live", revision).tool(tool(name, name, json!({"type":"object"}), |_: Value, _| async {
        Ok(17)
    }))
}

fn agent(events: Log, visible: bool) -> Result<Agent, Error> {
    let program = CodeModeTool::builder(Executor(events), 3)
        .code_mode()
        .map_err(|e| Error::config(e.message))?;
    let program = if visible {
        program.exposure(ai_agent_sdk::code_mode::ProgramExposure::Both)
    } else {
        program
    };
    Agent::builder("a")
        .model("offline", "gpt-6-luna")
        .instructions("Work.")
        .program(program.allow([ProgramSelector::source("live")]))
        .tool(tool("local", "local", json!({"type":"object"}), |_: Value, _| async {
            Ok(1)
        }))
        .build()
}

#[tokio::test]
async fn replacement_and_removal_refresh_catalog_and_visibility_between_turns() -> Test {
    replay(false, include_str!("program_live.json")).await?;
    replay(true, include_str!("program_order.json")).await
}

async fn replay(visible: bool, expected: &str) -> Test {
    let events = Log::default();
    let tools = Log::default();
    let requests = tools.clone();
    let mut session = agent(events.clone(), visible)?
        .session()
        .model_provider("offline", move |request: ModelRequest| {
            let mut count = 0;
            if let Ok(mut log) = requests.lock() {
                log.push(json!(request.tools.iter().map(|t| &t.name).collect::<Vec<_>>()));
                count = log.len();
            }
            if count % 2 == 1 {
                model_stream([
                    Chunk::tool_call(0, format!("p{count}"), "run_code", json!({"code":"check"})),
                    Chunk::Finish(Finish::ToolCalls),
                ])
            } else {
                model_stream([Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)])
            }
        })
        .open()?;
    session.register_tool_source(source("0", "read"))?;
    if visible {
        session.register_tool_source(ToolSourceSnapshot::new("also", "0").tool(tool(
            "public",
            "public",
            json!({"type":"object"}),
            |_: Value, _| async { Ok(3) },
        )))?;
    }
    assert!(session.register_tool_source(source("bad", "local")).is_err());
    session.run("check read").await?;
    session.register_tool_source(source("1", "search"))?;
    session.run("check search").await?;
    assert!(session.remove_tool_source("live")?);
    assert!(!session.remove_tool_source("live")?);
    session.run("check ").await?;
    let expected: Value = serde_json::from_str(expected)?;
    assert_eq!(
        expected,
        json!({"events":*events.lock().map_err(|_|"events")?,"tools":*tools.lock().map_err(|_|"tools")?})
    );
    Ok(())
}

#[test]
fn standalone_and_mcp_discovery_capture_the_bound_source() -> Test {
    use ai_agent_sdk::Tool;
    let program = CodeModeTool::builder(Executor(Log::default()), 1).for_mcp(["read"])?;
    let host = Agent::builder("test")
        .model("offline", "gpt-6-luna")
        .instructions("Work.")
        .program(program)
        .build()?
        .session()
        .tool_source(source("v1", "read"))?
        .program_host()?;
    assert_eq!(host.descriptors("code")?.first().map(|t| t.name()), Some("read"));
    assert!(host.mcp_tool("code")?.schema().description.contains("read(input:"));
    Ok(())
}
