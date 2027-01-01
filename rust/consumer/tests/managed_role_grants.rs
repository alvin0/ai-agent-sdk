//! A restricted role does not carry grants from the worker session.
use ai_agent_sdk::{
    Agent, Chunk, Content, Finish, ModelRequest, Team,
    code_mode::{CodeModeBridge, CodeModeExecutor, CodeModeRequest, CodeModeRunResult, CodeModeTool, ProgramExposure},
    model_stream,
    team::{Task, TeamOptions, WorkerRole},
    tool,
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
type Log = Arc<Mutex<Vec<Value>>>;
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct Executor(Log);

fn push(log: &Log, value: Value) {
    log.lock().unwrap_or_else(|error| error.into_inner()).push(value);
}

impl CodeModeExecutor for Executor {
    async fn execute(&self, _: CodeModeRequest, bridge: &mut CodeModeBridge<'_>) -> CodeModeRunResult {
        push(&self.0, json!("report"));
        let receipt = bridge.call("read", json!({}), false).await;
        push(
            &self.0,
            receipt.map_or_else(|fault| json!(fault.code), |reply| reply.value),
        );
        CodeModeRunResult::success(json!(1))
    }
}

fn model(capture: Log) -> impl ai_agent_sdk::Model {
    let called = AtomicBool::new(false);
    move |request: ModelRequest| {
        if called.swap(true, Ordering::Relaxed) {
            if let Some(denial) = request.messages.iter().flat_map(|m| m.blocks()).find_map(|b| match b {
                Content::ToolResult { blocks, .. } => Some(blocks),
                _ => None,
            }) {
                push(&capture, json!(denial));
            }
            model_stream([Chunk::text_end(0, "done"), Chunk::Finish(Finish::Stop)])
        } else {
            push(
                &capture,
                json!(request.tools.iter().map(|t| &t.name).collect::<Vec<_>>()),
            );
            model_stream([
                Chunk::tool_call(0, "a", "report", json!({"code":"go"})),
                Chunk::Finish(Finish::ToolCalls),
            ])
        }
    }
}
fn template(case: &str, log: &Log) -> Test<Agent> {
    let builder = CodeModeTool::builder(Executor(log.clone()), 1000);
    let script = match case {
        "managed" | "narrowed" => builder
            .code_mode()?
            .name("report")
            .allow(["read"])
            .exposure(ProgramExposure::Both),
        _ => builder.for_agent(["read"])?.name("report"),
    };
    let record = log.clone();
    let worker = Agent::builder("template")
        .model("p", "gpt-6-luna")
        .tool(tool("read", "read", json!({"type":"object"}), move |_: Value, _| {
            push(&record, json!("read"));
            async { Ok(7) }
        }))
        .program(script)
        .build()?;
    Ok(worker)
}
async fn observe(case: &str) -> Test<Value> {
    let log = Log::default();
    let worker = template(case, &log)?;
    let lead = Agent::builder("lead").model("p", "gpt-6-luna").build()?;
    let mut role = WorkerRole::new("reader", "r");
    role.tools = match case {
        "unrestricted" => None,
        "narrowed" => Some(["report".to_owned()].into()),
        _ => Some(["report".to_owned(), "read".to_owned()].into()),
    };
    let views = Log::default();
    let session = worker.session().model_provider("p", model(views.clone()));
    let options = TeamOptions {
        roles: vec![role],
        ..Default::default()
    };
    let team = Team::builder(
        lead.session()
            .model_provider("p", |_: ModelRequest| model_stream([Chunk::Finish(Finish::Stop)])),
        session,
    )
    .options(options)
    .open()?;
    let handle = team
        .spawn(Task {
            name: "alpha".into(),
            task: "x".into(),
            role: Some("reader".into()),
            ..Task::default()
        })
        .await?;
    let reply = handle.result().await;
    team.close().await?;
    assert_eq!(reply?.text, "done");
    let seen = log.lock().map_err(|_| "calls")?.clone();
    let data = views.lock().map_err(|_| "data")?;
    let mut row = json!({"seen":seen,"tools":data.first()});
    if case == "limited" {
        let denial = data.get(1).ok_or("missing refusal")?;
        row.as_object_mut()
            .ok_or("missing object")?
            .insert("denial".into(), denial.clone());
    }
    Ok(row)
}

#[tokio::test]
async fn a_role_allowlist_does_not_transfer_program_grants() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("managed_role_grants.json"))?;
    for name in ["unrestricted", "limited", "managed", "narrowed"] {
        assert_eq!(fixture.get(name), Some(&observe(name).await?));
    }
    Ok(())
}
