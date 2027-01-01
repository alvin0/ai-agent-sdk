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
struct Release(Log);

impl CodeModeExecutor for Release {
    async fn execute(&self, _: CodeModeRequest, bridge: &mut CodeModeBridge<'_>) -> CodeModeRunResult {
        let result = bridge.call("read", json!({}), true).await;
        let handle = result.as_ref().ok().and_then(|value| value.handle.as_deref());
        let key = handle.unwrap_or_default();
        let before = bridge.load(key).map_or_else(|e| json!(e.code), |r| r.value);
        let removed = bridge.release(key);
        let again = bridge.release(key);
        let after = bridge.load(key).map_or_else(|e| json!(e.code), |r| r.value);
        if let Ok(mut log) = self.0.lock() {
            log.push(json!([result.is_ok(), handle.is_none()]));
            log.extend([before, json!(removed), json!(again), after]);
        }
        CodeModeRunResult::success(json!(3))
    }
}

async fn retention(standalone: bool, large: bool, expected: &Value) -> Test {
    use ai_agent_sdk::{Cancel, code_mode::ProgramInvocation};
    let log = Log::default();
    let program = CodeModeTool::builder(Release(log.clone()), 1)
        .for_agent(["read"])?
        .name("owner");
    let read = tool(
        "read",
        "read",
        json!({"type":"object"}),
        move |_: Value, _| async move {
            Ok(if large {
                "x".repeat(1_100_000)
            } else {
                "kept".to_owned()
            })
        },
    );
    let agent = Agent::builder("a")
        .model("offline", "gpt-6-luna")
        .instructions("Work.")
        .program(program)
        .tool(read)
        .build()?;
    if standalone {
        let host = agent.session().program_host()?;
        host.run("owner", ProgramInvocation::new("r", "go", Cancel::new()))
            .await?;
    } else {
        let step = std::sync::atomic::AtomicBool::new(false);
        let mut session = agent
            .session()
            .model_provider("offline", move |_: ModelRequest| {
                use std::sync::atomic::Ordering;
                if step.swap(true, Ordering::SeqCst) {
                    model_stream([Chunk::text_end(0, "done"), Chunk::Finish(Finish::Stop)])
                } else {
                    model_stream([
                        Chunk::tool_call(0, "r", "owner", json!({"code":"go"})),
                        Chunk::Finish(Finish::ToolCalls),
                    ])
                }
            })
            .open()?;
        session.run("read").await?;
    }
    assert_eq!(&json!(*log.lock().map_err(|_| "log")?), expected);
    Ok(())
}

#[tokio::test]
async fn releasing_a_retained_value_is_idempotent_in_both_hosts() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("live_programs.json"))?;
    for standalone in [true, false] {
        retention(standalone, false, fixture.get("retained").ok_or("retained")?).await?;
        retention(standalone, true, fixture.get("refused").ok_or("refused")?).await?;
    }
    Ok(())
}
