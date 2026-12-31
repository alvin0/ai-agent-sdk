//! Grants, narrowing and retained values across two program activations.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, ModelRequest, ToolChoice,
    code_mode::{
        CallStyle, CodeModeBridge, CodeModeExecutor, CodeModeLimits, CodeModeRequest, CodeModeRunResult, CodeModeTool,
        ProgramExposure, ProgramScope, ProgramSelector, normalize_code, render_code_mode_types,
    },
    tool,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Log = Arc<Mutex<Vec<Value>>>;
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct Recorder {
    events: Log,
    handle: Mutex<String>,
}

fn record(log: &Log, item: Value) {
    if let Ok(mut entries) = log.lock() {
        entries.push(item);
    }
}

impl CodeModeExecutor for Recorder {
    async fn execute(&self, request: CodeModeRequest, bridge: &mut CodeModeBridge<'_>) -> CodeModeRunResult {
        let catalog = request.catalog.iter().map(|t| t.name()).collect::<Vec<_>>();
        record(&self.events, json!({"catalog":catalog,"wall":request.limits.wall_ms}));
        if request.code == "types" {
            let full = render_code_mode_types(&request.catalog, CallStyle::Async, None);
            let short = render_code_mode_types(&request.catalog, CallStyle::Async, Some(8));
            let source = normalize_code("  return 4  ", CallStyle::Async);
            record(&self.events, json!([full.ok(), short.ok(), source.lines().next()]));
        } else if request.code == "save" {
            let first = bridge.call("read", json!({}), true).await;
            if let Ok(mut handle) = self.handle.lock() {
                *handle = first
                    .as_ref()
                    .ok()
                    .and_then(|reply| reply.handle.clone())
                    .unwrap_or_default();
            }
            let second = bridge.call("write", json!({}), false).await;
            let status = second.err().map_or_else(|| "ok".to_owned(), |e| e.code);
            record(&self.events, json!([first.is_ok(), status]));
        } else {
            let key = self.handle.lock().ok().map(|h| h.clone()).unwrap_or_default();
            let event = match bridge.load(&key) {
                Ok(r) => json!([r.value, r.schema, r.provenance.parent_call_id]),
                Err(e) => json!(e.code),
            };
            record(&self.events, event);
        }
        CodeModeRunResult::success(json!("ran"))
    }
}

fn narrow(mode: &str) -> Option<ProgramScope> {
    let scope = ProgramScope::default();
    Some(match mode {
        "disabled" => ProgramScope::disabled(),
        "group" => scope.allow(["read", "write"]),
        "inherit" | "outside" => scope.allow(["read"]),
        "narrow" => scope.allow(["read"]).code_only().max_calls(1).wall_ms(500),
        "widen" => scope.exposure(ProgramExposure::Both),
        "extra" => scope.max_calls(2),
        "time" => scope.wall_ms(2000),
        _ => return None,
    })
}

fn reply(mode: &str, turn: usize) -> Vec<Chunk> {
    let name = if mode == "named" { "js" } else { "run_code" };
    let call = match (mode, turn) {
        ("hidden", 1) => Some(Chunk::tool_call(0, "p", "read", json!({}))),
        ("types", 1) => Some(Chunk::tool_call(0, "p", name, json!({"code":"types"}))),
        ("disabled" | "hidden" | "types", _) => None,
        (_, 1) => Some(Chunk::tool_call(0, "p", name, json!({"code":"save"}))),
        (_, 2) => Some(Chunk::tool_call(0, "q", name, json!({"code":"load"}))),
        _ => None,
    };
    if let Some(call) = call {
        vec![call, Chunk::usage(5, 2), Chunk::Finish(Finish::ToolCalls)]
    } else {
        vec![
            Chunk::text_end(0, "ok"),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::Stop),
        ]
    }
}

async fn run(mode: &'static str) -> Test<Value> {
    let events = Log::default();
    let script = Recorder {
        events: events.clone(),
        handle: Mutex::default(),
    };
    let mut limits = CodeModeLimits::default();
    limits.wall_ms = 1000;
    let program = CodeModeTool::builder(script, if mode == "extra" { 1 } else { 1000 })
        .limits(limits)
        .code_mode()?;
    let program = match mode {
        "both" | "narrow" => program.exposure(ProgramExposure::Both),
        "group" => program.allow([ProgramSelector::source("group")]),
        "named" => program.name("js").allow(["read"]),
        "outside" => program.allow(["write"]),
        "collide" => program.name("read"),
        _ => program,
    };
    let mut builder = Agent::builder("a")
        .instructions("x")
        .model("p", "test")
        .tool(tool("read", "read", json!({"type":"object"}), |_: Value, _| async {
            Ok(7)
        }))
        .tool(tool("write", "write", json!({"type":"object"}), |_: Value, _| async {
            Ok(8)
        }))
        .program(program);
    if mode == "group" {
        builder = builder.tool_source("group", ["read"]);
    }
    if mode == "forced" {
        builder = builder.tool_choice(ToolChoice::Tool("read".into()));
    }
    let tools = Log::default();
    let requests = tools.clone();
    let mut builder = builder
        .build()?
        .session()
        .model_provider("p", move |input: ModelRequest| {
            record(
                &requests,
                json!(input.tools.iter().map(|t| &t.name).collect::<Vec<_>>()),
            );
            let step = requests.lock().map(|v| v.len()).unwrap_or_default();
            stream::iter(reply(mode, step).into_iter().map(Ok::<_, Error>))
        });
    if let Some(scope) = narrow(mode) {
        builder = builder.code_mode(scope);
    }
    let mut session = builder.open()?;
    let reply = session.run("hi").await?;
    Ok(json!({"mode":mode,"calls":reply.tool_calls,
        "tools":*tools.lock().map_err(|_|"model")?,"events":*events.lock().map_err(|_|"program")?}))
}

#[tokio::test]
async fn grant_narrowing_visibility_and_retention_match_typescript() -> Test {
    let expected: Vec<Value> = serde_json::from_str(include_str!("program_access.json"))?;
    for mode in [
        "default", "group", "hidden", "types", "both", "disabled", "named", "inherit", "narrow", "outside", "widen",
        "extra", "time", "collide", "forced",
    ] {
        let row = expected
            .iter()
            .find(|item| item.get("mode") == Some(&json!(mode)))
            .ok_or("missing case")?;
        let actual = run(mode)
            .await
            .unwrap_or_else(|error| json!({"mode":mode,"error":error.to_string()}));
        assert_eq!(&actual, row, "{mode}");
    }
    Ok(())
}
