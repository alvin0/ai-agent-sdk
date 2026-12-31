//! Run a program without providing a model. Do not leak results between calls on the same host.
use ai_agent_sdk::{
    Agent, ApprovalBroker, ApprovalDecision, Cancel, Tool, ToolContext, ToolDecision, ToolInterceptor,
    code_mode::{
        CodeModeBridge, CodeModeExecutor, CodeModeRequest, CodeModeRunResult, CodeModeTool, ProgramInvocation,
    },
    tool,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Log = Arc<Mutex<Vec<Value>>>;

fn record(log: &Log, item: Value) {
    if let Ok(mut rows) = log.lock() {
        rows.push(item);
    }
}

struct Script {
    events: Log,
    handle: Mutex<String>,
}

impl CodeModeExecutor for Script {
    async fn execute(&self, request: CodeModeRequest, bridge: &mut CodeModeBridge<'_>) -> CodeModeRunResult {
        if request.code == "check" {
            let handle = self.handle.lock().map(|key| key.clone()).unwrap_or_default();
            record(&self.events, json!(["retained", bridge.load(&handle).is_ok()]));
        } else {
            let first = bridge.call("read", json!({}), true).await;
            if let Ok(reply) = &first
                && let Ok(mut handle) = self.handle.lock()
            {
                *handle = reply.handle.clone().unwrap_or_default();
            }
            record(
                &self.events,
                json!([
                    "child",
                    first.map_or_else(|e| json!(e.code), |r| json!([r.value, r.schema]))
                ]),
            );
            let next = bridge.call("read", json!({}), false).await;
            record(
                &self.events,
                json!(["more", next.map_or_else(|e| json!(e.code), |r| r.value)]),
            );
        }
        CodeModeRunResult::success(json!(request.code))
    }
}

fn guard(log: Log) -> ToolInterceptor {
    ToolInterceptor::new().before(move |input| {
        record(&log, json!(["before", input.tool_name]));
        std::future::ready(if input.tool_name == "read" {
            ToolDecision::Ask("check".into())
        } else {
            ToolDecision::Continue
        })
    })
}

fn child(body: Log, mode: &str) -> impl ai_agent_sdk::Tool {
    let child = tool(
        "read",
        "read",
        json!({"type":"object"}),
        move |_: Value, context: ToolContext| {
            record(&body, json!(["body", context.turn, context.step]));
            if let Some(log) = context.logger {
                let fields = serde_json::Map::from_iter([("step".to_owned(), json!(context.step))]);
                log(ai_agent_sdk::observability::LogLevel::Info, "read", &fields);
            }
            async { Ok(17) }
        },
    );
    child.output_schema(json!({"type": if mode=="mismatch"{"string"}else{"integer"}}))
}

async fn run(mode: &'static str) -> Test<Value> {
    let events = Log::default();
    let broker = events.clone();
    let logger = events.clone();
    let child = child(events.clone(), mode);
    let script = Script {
        events: events.clone(),
        handle: Mutex::default(),
    };
    let program = CodeModeTool::builder(script, 1)
        .for_agent(["read"])?
        .name("search")
        .description("Read data");
    let host = Agent::builder("a")
        .model("p", "test")
        .instructions("x")
        .tool(child)
        .program(program)
        .build()?
        .session()
        .tool_logger(move |_, message, fields| record(&logger, json!(["log", message, fields.get("step")])))
        .interceptor(guard(events.clone()))
        .approvals(ApprovalBroker::new(move |_| {
            record(&broker, json!("approval"));
            async move {
                Ok(if mode != "deny" {
                    ApprovalDecision::Allow
                } else {
                    ApprovalDecision::Deny
                })
            }
        }))
        .program_host()?;
    let descriptors = host.descriptors("search")?;
    let catalog = descriptors
        .iter()
        .map(|tool| json!([tool.name(), tool.output(), tool.output_schema()]))
        .collect::<Vec<_>>();
    for code in ["start", "check"] {
        let mut call = ProgramInvocation::new(code, code, Cancel::new());
        call.turn = 3;
        call.step = 4;
        let result = host.run("search", call).await?;
        let data = result
            .failure()
            .map_or_else(|| json!(result.value()), |(code, _)| json!(code));
        record(&events, json!(["parent", data]));
    }
    let rows = events.lock().map_err(|_| "log")?;
    Ok(json!({"mode":mode,"catalog":catalog,"events":*rows}))
}

#[tokio::test]
async fn standalone_calls_use_agent_policy_without_a_model_or_shared_results() -> Test {
    let expected: Value = serde_json::from_str(include_str!("program_host.json"))?;
    let actual = [run("allow").await?, run("deny").await?, run("mismatch").await?];
    assert_eq!(json!(actual), expected.get("hosts").cloned().ok_or("hosts")?);
    let mcp = [mcp("Read data").await?, mcp(&"語".repeat(5461)).await?];
    assert_eq!(json!(mcp), expected.get("mcp").cloned().ok_or("mcp")?);
    Ok(())
}

struct Mcp;

impl CodeModeExecutor for Mcp {
    async fn execute(&self, request: CodeModeRequest, bridge: &mut CodeModeBridge<'_>) -> CodeModeRunResult {
        if request.code == "fail" {
            return CodeModeRunResult::failure("GUEST", "guest failed");
        }
        let child = bridge.call("read", json!({}), false).await;
        CodeModeRunResult::success(child.map_or_else(|e| json!(e.code), |r| r.value)).logs(["log"])
    }
}

async fn mcp(description: &str) -> Test<Value> {
    let program = CodeModeTool::builder(Mcp, 1)
        .for_mcp(["read"])?
        .description(description);
    let child = tool("read", "read", json!({"type":"object"}), |_: Value, _| async { Ok(17) });
    let catalog = Agent::builder("a")
        .model("p", "test")
        .instructions("x")
        .tool(child)
        .program(program)
        .build()?
        .session()
        .program_host()?;
    let tool = catalog.mcp_tool("code")?;
    let schema = tool.schema();
    let mut events = vec![];
    for code in ["start", "fail"] {
        let call = tool.prepare(json!({"code":code}), ToolContext::new(code, 1, 1, Cancel::new()))?;
        match call.body.await {
            Ok(result) => events.push(result),
            Err(ai_agent_sdk::Error::Tool { code, message }) => events.push(json!([code, message])),
            Err(other) => return Err(other.into()),
        }
    }
    Ok(
        json!({"events":events,"description":schema.description.strip_prefix(description),
        "types":schema.parameters.get("description")}),
    )
}

#[tokio::test]
async fn concurrent_standalone_invocations_have_independent_cancellation() -> Test {
    let program = CodeModeTool::builder(Mcp, 1).for_agent(["read"])?;
    let child = tool("read", "read", json!({"type":"object"}), |_: Value, _| async { Ok(17) });
    let host = Agent::builder("a")
        .model("p", "test")
        .instructions("x")
        .tool(child)
        .program(program)
        .build()?
        .session()
        .program_host()?;
    let cancelled = Cancel::new();
    cancelled.cancel("caller");
    let first = host.run("run_code", ProgramInvocation::new("a", "start", cancelled));
    let second = host.run("run_code", ProgramInvocation::new("b", "start", Cancel::new()));
    let (one, two) = tokio::join!(first, second);
    assert!(matches!(one,Err(ai_agent_sdk::Error::Cancelled{reason}) if reason=="caller"));
    assert_eq!(two?.value().and_then(|v| v.get("result")), Some(&json!(17)));
    Ok(())
}

#[tokio::test]
async fn explicit_standalone_grants_check_the_same_declared_output_before_retaining_it() -> Test {
    use ai_agent_sdk::code_mode::{ChildAccess, NESTED_TOOL_ERROR_CODES};
    let child = tool("read", "read", json!({"type":"object"}), |_: Value, _| async { Ok(17) })
        .output_schema(json!({"type":"string"}));
    let program = CodeModeTool::builder(Mcp, 1)
        .grant(child, ChildAccess::Unconditional)
        .build()?;
    let reply = program.run(ProgramInvocation::new("a", "go", Cancel::new())).await?;
    let mismatch = NESTED_TOOL_ERROR_CODES
        .iter()
        .find(|entry| entry.0 == "OUTPUT_SCHEMA_MISMATCH")
        .ok_or("missing code")?;
    assert_eq!(reply.result, json!(mismatch.1));
    Ok(())
}

fn admission(mode: &str) -> Test<String> {
    let mut agent = Agent::builder("a").model("p", "test").instructions("x");
    let count = if mode == "many" { 17 } else { 2 };
    for i in 0..count {
        let index = if mode == "duplicate" { 0 } else { i };
        let allow = (mode == "nested" && i == 0).then_some("p1");
        let program = CodeModeTool::builder(Mcp, 1)
            .for_agent(allow)?
            .name(format!("p{index}"));
        agent = agent.program(program);
    }
    let error = agent.build().err().ok_or("accepted invalid grant")?;
    Ok(error.to_string())
}

async fn declarations(types: bool) -> Test<bool> {
    use ai_agent_sdk::{Chunk, Error, Finish, ModelRequest};
    let program = CodeModeTool::builder(Mcp, 1)
        .for_agent(["read"])?
        .name("p0")
        .types(types);
    let child = tool("read", "read", json!({"type":"object"}), |_: Value, _| async { Ok(17) });
    let mut session = Agent::builder("a")
        .model("p", "test")
        .instructions("x")
        .tool(child)
        .build()?
        .session()
        .program(program)?
        .model_provider("p", |request: ModelRequest| {
            let declared = request
                .messages
                .iter()
                .any(|message| json!(message).to_string().contains("declare const tools"));
            futures_util::stream::iter([
                Ok::<_, Error>(Chunk::text_end(0, declared.to_string())),
                Ok(Chunk::usage(1, 1)),
                Ok(Chunk::Finish(Finish::Stop)),
            ])
        })
        .open()?;
    Ok(session.run("hi").await?.text == "true")
}

#[tokio::test]
async fn explicit_grants_check_the_whole_graph_and_control_program_declarations() -> Test {
    let expected: Value = serde_json::from_str(include_str!("program_host.json"))?;
    let errors = [admission("duplicate")?, admission("nested")?, admission("many")?];
    assert_eq!(Some(&json!(errors)), expected.get("grants"));
    let declared = [declarations(true).await?, declarations(false).await?];
    assert_eq!(Some(&json!(declared)), expected.get("declarations"));
    Ok(())
}
