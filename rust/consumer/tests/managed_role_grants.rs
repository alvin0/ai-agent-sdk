//! Worker programs respect role grants and keep their session's background hooks and context.
use ai_agent_sdk::{
    Agent, Chunk, Content, Finish, Hook, HookData, HookEvent, HookOutput, ModelRequest, Team,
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

async fn hook_turn(managed: bool, background: bool) -> Test<Value> {
    let posts = Log::default();
    let log = posts.clone();
    let contexts = Log::default();
    let capture = contexts.clone();
    let model = move |request: ModelRequest| {
        let text = format!("{} {}", request.system, json!(request.messages));
        let first = capture.lock().is_ok_and(|items| items.is_empty());
        push(&capture, json!(text.matches("child-context-468").count()));
        model_stream(if first {
            [
                Chunk::tool_call(0, "a", "report", json!({"code":"go"})),
                Chunk::Finish(Finish::ToolCalls),
            ]
        } else {
            [Chunk::text_end(0, "done"), Chunk::Finish(Finish::Stop)]
        })
    };
    let worker = template("unrestricted", &Log::default())?;
    let session = worker.session().model_provider("p", model).lifecycle_hook(
        Hook::new(HookEvent::PostToolUse).background(background),
        move |input| {
            let mut reply = HookOutput::default();
            if let HookData::PostToolUse { tool, .. } = input.data() {
                push(&log, json!(tool.tool_name));
                if tool.tool_name == "read" {
                    reply = reply.additional_context("child-context-468");
                }
            }
            std::future::ready(Ok(reply))
        },
    );
    if managed {
        let lead = Agent::builder("lead").model("p", "gpt-6-luna").build()?;
        let team = Team::builder(
            lead.session()
                .model_provider("p", |_: ModelRequest| model_stream([Chunk::Finish(Finish::Stop)])),
            session,
        )
        .open()?;
        let handle = team
            .spawn(Task {
                name: "alpha".into(),
                task: "x".into(),
                ..Task::default()
            })
            .await?;
        let reply = handle.result().await;
        team.close().await?;
        assert_eq!(reply?.text, "done");
    } else {
        assert_eq!(session.open()?.run("x").await?.text, "done");
    }
    let context = contexts.lock().map_err(|_| "requests")?.clone();
    let posts = posts.lock().map_err(|_| "posts")?.clone();
    Ok(json!({"managed":managed,"background":background,"posts":posts,"context":context}))
}

#[tokio::test]
async fn child_hooks_carry_context_to_the_next_model_step() -> Test {
    let mut rows = Vec::new();
    for background in [false, true] {
        for managed in [false, true] {
            rows.push(hook_turn(managed, background).await?);
        }
    }
    let expected: Vec<Value> = serde_json::from_str(include_str!("child_hook_context.json"))?;
    assert_eq!(rows, expected);
    Ok(())
}

#[derive(Default)]
struct Pause {
    child: tokio::sync::Notify,
    answer: tokio::sync::Notify,
    resume: tokio::sync::Notify,
    ready: tokio::sync::Notify,
}
struct PausedParent(Arc<Pause>);

impl CodeModeExecutor for PausedParent {
    async fn execute(&self, _: CodeModeRequest, bridge: &mut CodeModeBridge<'_>) -> CodeModeRunResult {
        let receipt = bridge.call("read", json!({}), false).await;
        self.0.child.notify_one();
        self.0.resume.notified().await;
        CodeModeRunResult::success(json!(receipt.is_ok()))
    }
}

fn overlapping(pause: &Arc<Pause>) -> Test<Team> {
    let script = CodeModeTool::builder(PausedParent(pause.clone()), 1000)
        .for_agent(["read"])?
        .name("report");
    let worker = Agent::builder("template")
        .model("p", "gpt-6-luna")
        .tool(tool("read", "read", json!({"type":"object"}), |_: Value, _| async {
            Ok(7)
        }))
        .program(script)
        .build()?;
    let lead = Agent::builder("lead").model("p", "gpt-6-luna").build()?;
    let called = AtomicBool::new(false);
    let model = move |request: ModelRequest| {
        if !called.swap(true, Ordering::Relaxed) {
            return model_stream([
                Chunk::tool_call(0, "a", "report", json!({"code":"go"})),
                Chunk::Finish(Finish::ToolCalls),
            ]);
        }
        let context = format!("{} {}", request.system, json!(request.messages));
        let answer = if context.contains("worker-private-417") {
            "private"
        } else {
            "empty"
        };
        model_stream([Chunk::text_end(0, answer), Chunk::Finish(Finish::Stop)])
    };
    let signal = pause.clone();
    let session = worker.session().model_provider("p", model).lifecycle_hook(
        Hook::new(HookEvent::PostToolUse).background(true),
        move |input| {
            let signal = signal.clone();
            async move {
                let mut reply = HookOutput::default();
                if matches!(input.data(),HookData::PostToolUse{tool,..} if tool.tool_name=="read") {
                    signal.answer.notified().await;
                    reply = reply.additional_context("worker-private-417");
                    signal.ready.notify_one();
                }
                Ok(reply)
            }
        },
    );
    Ok(Team::builder(
        lead.session()
            .model_provider("p", |_: ModelRequest| model_stream([Chunk::Finish(Finish::Stop)])),
        session,
    )
    .limits(ai_agent_sdk::team::Limits {
        workers: Some(2),
        ..Default::default()
    })
    .open()?)
}

#[tokio::test]
async fn a_pending_program_keeps_its_own_workers_background_context() -> Test {
    let pause = Arc::new(Pause::default());
    let team = overlapping(&pause)?;
    let task = |name: &str| Task {
        name: name.into(),
        task: "x".into(),
        ..Task::default()
    };
    let first = team.spawn(task("alpha")).await?;
    let other = tokio::time::timeout(std::time::Duration::from_secs(3), async {
        pause.child.notified().await;
        pause.answer.notify_one();
        pause.ready.notified().await;
        team.spawn(task("beta")).await?.result().await
    })
    .await??;
    pause.resume.notify_one();
    let reply = first.result().await?;
    team.close().await?;
    assert_eq!(other.text, "empty");
    assert_eq!(reply.text, "private");
    Ok(())
}

#[tokio::test]
async fn removing_one_worker_cancels_only_its_background_hooks() -> Test {
    use std::time::Duration;
    use tokio::time::timeout;
    let (signal, mut receive) = tokio::sync::mpsc::unbounded_channel();
    let model = |_: ModelRequest| model_stream([Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)]);
    let agent = |id: &str| Agent::builder(id).model("p", "gpt-6-luna").build();
    let lead = agent("lead")?.session().model_provider("p", model);
    let worker = agent("worker")?.session().model_provider("p", model).lifecycle_hook(
        Hook::new(HookEvent::Stop).background(true),
        move |input| {
            let sent = signal.send(input.cancel);
            async move {
                sent.map_err(|_| ai_agent_sdk::Error::host("missing test receiver"))?;
                std::future::pending().await
            }
        },
    );
    let team = Team::builder(lead, worker).open()?;
    let task = |name: &str| Task {
        name: name.to_owned(),
        task: "x".into(),
        ..Task::default()
    };
    let first = team.spawn(task("alpha")).await?;
    let wait = Duration::from_secs(3);
    assert_eq!(timeout(wait, first.result()).await??.text, "ok");
    let a = receive.try_recv()?;
    let second = team.spawn(task("beta")).await?;
    assert_eq!(timeout(wait, second.result()).await??.text, "ok");
    let b = receive.try_recv()?;
    assert!(a.reason().is_none());
    team.remove_worker(&first).await?;
    timeout(wait, a.cancelled()).await?;
    assert!(b.reason().is_none());
    team.close().await?;
    timeout(wait, b.cancelled()).await?;
    Ok(())
}
