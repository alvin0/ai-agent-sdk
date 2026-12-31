//! A program must inherit the active turn's capabilities, accounting and callback order.
use ai_agent_sdk::{
    Agent, AgentMode, ApprovalBroker, ApprovalDecision, Chunk, Error, Finish, ModelRequest, PostToolDecision,
    ToolDecision, ToolInterceptor, UserInputResponse, tool,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Log = Arc<Mutex<Vec<Value>>>;
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn record(log: &Log, item: Value) {
    if let Ok(mut rows) = log.lock() {
        rows.push(item);
    }
}

fn review(mode: &'static str, log: &Log) -> ToolInterceptor {
    let after = log.clone();
    let before = log.clone();
    ToolInterceptor::new()
        .before(move |input| {
            record(&before, json!(format!("before {}", input.tool_name)));
            let answer = if input.tool_name == "child" && matches!(mode, "allow" | "deny") {
                ToolDecision::Ask("check".into())
            } else {
                ToolDecision::Continue
            };
            std::future::ready(answer)
        })
        .after(move |input| {
            record(&after, json!(format!("after {}", input.call.tool_name)));
            let answer = if input.call.tool_name == "child" && mode == "filter" {
                PostToolDecision::block("filtered", "BLOCKED")
            } else {
                PostToolDecision::Continue
            };
            std::future::ready(answer)
        })
}

fn question() -> Value {
    json!({"questions":[{"id":"q","header":"Pick","question":"Which?",
        "options":[{"label":"A","description":"A option"},{"label":"B","description":"B option"}]}]})
}

fn respond(input: ModelRequest) -> impl futures_util::Stream<Item = Result<Chunk, Error>> {
    let second = input
        .messages
        .iter()
        .flat_map(|m| m.content.iter())
        .any(|b| b.kind == "tool-result");
    let rows = if second {
        vec![
            Chunk::text_end(0, "ok"),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::Stop),
        ]
    } else {
        vec![
            Chunk::tool_call(0, "a", "run_code", json!({"code":"go"})),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::ToolCalls),
        ]
    };
    stream::iter(rows.into_iter().map(Ok))
}

async fn scenario(mode: &'static str) -> Test<Value> {
    let log = Log::default();
    let children = Log::default();
    let body = log.clone();
    let ask = log.clone();
    let broker = log.clone();
    let child = tool("child", "child", json!({"type":"object"}), move |_: Value, _| {
        record(&body, json!("body"));
        async move {
            if mode == "error" {
                return Err(Error::tool("worker failed"));
            }
            Ok(7)
        }
    });
    let builder = Agent::builder("a")
        .instructions("x")
        .model("p", "test")
        .mode(if asks(mode) {
            AgentMode::DeepHumanInLoop
        } else {
            AgentMode::Basic
        })
        .tool(child)
        .program(program(mode, &log, &children)?)
        .build()?
        .session()
        .model_provider("p", respond)
        .interceptor(review(mode, &log))
        .approvals(ApprovalBroker::new(move |_| {
            record(&broker, json!("approval"));
            async move {
                Ok(if mode == "deny" {
                    ApprovalDecision::Deny
                } else {
                    ApprovalDecision::Allow
                })
            }
        }))
        .user_input_timeout(Duration::from_millis(if mode == "timeout" { 20 } else { 2000 }))
        .user_input(move |_| {
            record(&ask, json!("question"));
            reply(mode)
        });
    let mut session = ancestry(builder, &log).open()?;
    let reply = session.run("hi").await?;
    Ok(json!({"mode":mode,"text":reply.text,"total":reply.tool_calls,
        "events":*log.lock().map_err(|_|"log")?,"children":*children.lock().map_err(|_|"children")?}))
}

#[tokio::test]
async fn children_share_turn_policy_and_approval_without_counting_refusals() -> Test {
    let expected: Vec<Value> = serde_json::from_str(include_str!("program_policies.json"))?;
    for mode in [
        "pass", "error", "twice", "limit", "allow", "deny", "filter", "question", "abort", "missing", "failed",
        "timeout", "wait",
    ] {
        let row = expected
            .iter()
            .find(|row| row.get("mode") == Some(&json!(mode)))
            .ok_or("case")?;
        assert_eq!(&scenario(mode).await?, row, "{mode}");
    }
    Ok(())
}

use ai_agent_sdk::code_mode::{
    AgentProgram, CodeModeBridge, CodeModeExecutor, CodeModeRequest, CodeModeRunResult, CodeModeTool,
};

struct Script {
    mode: &'static str,
    log: Log,
    children: Log,
}

impl CodeModeExecutor for Script {
    async fn execute(&self, request: CodeModeRequest, bridge: &mut CodeModeBridge<'_>) -> CodeModeRunResult {
        assert_eq!(request.code, "go");
        record(&self.log, json!("start"));
        let (name, args) = if asks(self.mode) {
            ("request_user_input", question())
        } else {
            ("child", json!({}))
        };
        let count = if matches!(self.mode, "twice" | "limit") { 2 } else { 1 };
        for _ in 0..count {
            let result = match bridge.call(name, args.clone(), false).await {
                Ok(value) => json!({"ok":true,"value":value.value,"schema":value.schema}),
                Err(error) => json!({"ok":false,"code":error.code,"message":error.message}),
            };
            record(&self.children, result);
        }
        record(&self.log, json!("complete"));
        CodeModeRunResult::success(json!("done"))
    }
}

fn program(mode: &'static str, log: &Log, children: &Log) -> Test<AgentProgram> {
    let maximum = if mode == "limit" { 1 } else { 3 };
    let script = Script {
        mode,
        log: log.clone(),
        children: children.clone(),
    };
    let name = if asks(mode) { "request_user_input" } else { "child" };
    let mut limits = CodeModeLimits::default();
    if mode == "wait" {
        limits.wall_ms = 250;
    }
    Ok(CodeModeTool::builder(script, maximum)
        .limits(limits)
        .for_agent([name])?)
}

use ai_agent_sdk::{
    Hook, HookData, HookEvent, HookOutput, SessionBuilder, UserInputDecision, code_mode::CodeModeLimits,
};
use std::time::Duration;

fn asks(mode: &str) -> bool {
    matches!(mode, "question" | "abort" | "missing" | "failed" | "timeout" | "wait")
}

fn ancestry(mut session: SessionBuilder, log: &Log) -> SessionBuilder {
    for (kind, label) in [
        (HookEvent::PreToolUse, "PreToolUse"),
        (HookEvent::PostToolUse, "PostToolUse"),
        (HookEvent::PostToolUseFailure, "PostToolUseFailure"),
        (HookEvent::PermissionRequest, "PermissionRequest"),
        (HookEvent::PermissionDenied, "PermissionDenied"),
    ] {
        let log = log.clone();
        session = session.lifecycle_hook(Hook::new(kind), move |input| {
            let tool = match input.data() {
                HookData::PreToolUse { tool, .. }
                | HookData::PostToolUse { tool, .. }
                | HookData::PostToolUseFailure { tool, .. }
                | HookData::PermissionRequest { tool, .. }
                | HookData::PermissionDenied { tool, .. } => Some(tool),
                _ => None,
            };
            if let Some(tool) = tool {
                let parent = tool.parent_call_id.as_deref().unwrap_or("-");
                record(&log, json!(format!("{label} {} {parent}", tool.tool_name)));
            }
            std::future::ready(Ok(HookOutput::default()))
        });
    }
    session
}

async fn reply(mode: &str) -> UserInputDecision {
    match mode {
        "abort" => return UserInputDecision::Abort,
        "failed" => return UserInputDecision::Failed("broker failed".into()),
        "missing" => return UserInputResponse::default().into(),
        "timeout" => return std::future::pending().await,
        "wait" => tokio::time::sleep(Duration::from_millis(500)).await,
        _ => {}
    }
    UserInputResponse::default().answer("q", "A").into()
}

#[tokio::test]
async fn fixed_answers_resume_the_child_after_the_request_event() -> Test {
    use ai_agent_sdk::Event;
    let children = Log::default();
    let mut session = Agent::builder("a")
        .instructions("x")
        .model("p", "test")
        .mode(AgentMode::DeepHumanInLoop)
        .program(program("question", &Log::default(), &children)?)
        .build()?
        .session()
        .model_provider("p", respond)
        .fixed_user_input_broker(UserInputResponse::default().answer("q", "A"))
        .open()?;
    let mut run = session.stream("hi");
    let mut notices = Vec::new();
    while let Some(event) = run.next().await {
        match event? {
            Event::UserInputRequest => notices.push("ask"),
            Event::UserInputResponse => notices.push("reply"),
            _ => {}
        }
    }
    assert_eq!(notices, ["ask", "reply"]);
    assert_eq!(run.finish().await?.text, "ok");
    let rows: Vec<Value> = serde_json::from_str(include_str!("program_policies.json"))?;
    let expected = rows
        .iter()
        .find(|row| row.get("mode") == Some(&json!("question")))
        .ok_or("case")?;
    assert_eq!(
        Some(&json!(*children.lock().map_err(|_| "children")?)),
        expected.get("children")
    );
    Ok(())
}
