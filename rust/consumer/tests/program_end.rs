//! Model-visible output and cancellation ordering from TypeScript 0.1.19, including QuickJS wall time.
use ai_agent_sdk::{
    Agent, AgentMode, ApprovalBroker, Cancel, Chunk, Content, Error, Finish, Limits, ModelRequest, Session,
    ToolDecision, ToolInterceptor,
    code_mode::{CodeModeBridge, CodeModeExecutor, CodeModeLimits, CodeModeRequest, CodeModeRunResult, CodeModeTool},
    model_stream, tool,
};
use serde_json::{Value, json};
use std::{
    future::pending,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::Notify,
    time::{sleep, timeout},
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Default)]
struct Probe {
    started: Arc<Notify>,
    events: Arc<Mutex<Vec<String>>>,
    replies: Arc<Mutex<Vec<String>>>,
}
impl Probe {
    fn record(&self, value: &str) {
        if let Ok(mut events) = self.events.lock() {
            events.push(value.to_owned());
        }
    }
    fn entered(&self, value: &str) {
        self.record(value);
        self.started.notify_one();
    }
    fn respond(&self, request: ModelRequest, mode: &str) -> [Chunk; 2] {
        let rows = request
            .messages
            .iter()
            .flat_map(|m| m.blocks())
            .filter_map(|block| {
                let Content::ToolResult { blocks, .. } = block else {
                    return None;
                };
                Some(
                    blocks
                        .iter()
                        .filter_map(|b| b.fields.get("text")?.as_str())
                        .collect::<String>(),
                )
            })
            .collect::<Vec<_>>();
        let n = rows.len();
        if let Ok(mut replies) = self.replies.lock() {
            *replies = rows;
        }
        let next = match n {
            0 => program_call("a"),
            1 if mode.contains("again") => program_call("b"),
            1 => Chunk::tool_call(0, "b", "wait", json!({})),
            _ => return [Chunk::text_end(0, "end"), Chunk::Finish(Finish::Stop)],
        };
        [next, Chunk::Finish(Finish::ToolCalls)]
    }
}

fn program_call(id: &str) -> Chunk {
    Chunk::tool_call(0, id, "run_code", json!({"code":"return tools.child({})"}))
}

struct Script {
    mode: &'static str,
    probe: Probe,
}
impl CodeModeExecutor for Script {
    async fn execute(&self, _: CodeModeRequest, bridge: &mut CodeModeBridge<'_>) -> CodeModeRunResult {
        let (name, args) = if self.mode == "question" {
            (
                "request_user_input",
                json!({"questions":[{"id":"q","header":"Pick","question":"Which?",
                "options":[{"label":"A","description":"A option"},{"label":"B","description":"B option"}]}]}),
            )
        } else {
            ("child", json!({}))
        };
        tokio::select! {
            _=bridge.call(name,args,false)=>CodeModeRunResult::success(json!("unexpected return")),
            () = self.probe.started.notified(), if !self.mode.starts_with("wall") => {
                CodeModeRunResult::success(json!("left"))
            }
        }
    }
}

async fn body(mode: &str, cancel: Cancel, log: Probe) -> Result<u32, Error> {
    if mode == "wall stop" {
        let _guard = Guard(log.clone(), cancel);
        log.entered("body");
        return pending().await;
    }
    log.entered("body");
    if mode.contains("deaf") {
        sleep(Duration::from_millis(1200)).await;
        log.record("child done");
        return Ok(7);
    }
    cancel.cancelled().await;
    log.record("child aborted");
    Err(Error::tool("aborted"))
}

fn agent(mode: &'static str, probe: &Probe) -> Test<Agent> {
    let a = probe.clone();
    let b = probe.clone();
    let child = tool("child", "child", json!({"type":"object"}), move |_: Value, ctx| {
        body(mode, ctx.cancel, a.clone())
    });
    let wait = tool("wait", "wait", json!({"type":"object"}), move |_: Value, _| {
        b.record("wait");
        async { Ok(1) }
    });
    let mut policy = CodeModeLimits::default();
    if mode.starts_with("wall") {
        policy.wall_ms = 750;
    }
    let question = mode == "question";
    let program = CodeModeTool::builder(
        Script {
            mode,
            probe: probe.clone(),
        },
        3,
    )
    .limits(policy)
    .for_agent([if question { "request_user_input" } else { "child" }])?;
    let agent = Agent::builder("a")
        .instructions("x")
        .model("p", "gpt-6-luna")
        .mode(if question {
            AgentMode::DeepHumanInLoop
        } else {
            AgentMode::Basic
        })
        .tool(child)
        .tool(wait)
        .program(program)
        .build()?;
    Ok(agent)
}

fn open(mode: &'static str, probe: &Probe, limits: Limits) -> Test<Session> {
    let provider = probe.clone();
    let broker = probe.clone();
    let request = probe.clone();
    let session = agent(mode, probe)?.session().limits(limits);
    let session = if mode == "ledger" {
        session.ledger_limits(ai_agent_sdk::LedgerLimits {
            max_tool_calls: Some(1),
            ..Default::default()
        })
    } else {
        session
    };
    let session = session
        .model_provider("p", move |req| model_stream(provider.respond(req, mode)))
        .interceptor(ToolInterceptor::new().before(move |r| {
            std::future::ready(if r.tool_name == "child" && mode == "approval" {
                ToolDecision::Ask("check".into())
            } else {
                ToolDecision::Continue
            })
        }))
        .approvals(ApprovalBroker::new(move |_| {
            broker.entered("approval");
            pending()
        }))
        .user_input(move |_| {
            request.entered("question");
            pending::<ai_agent_sdk::UserInputDecision>()
        })
        .open()?;
    Ok(session)
}

#[tokio::test(start_paused = true)]
async fn program_end_drains_children_before_the_next_tool() -> Test {
    let rows: Vec<Value> = serde_json::from_str(include_str!("program_end.json"))?;
    for mode in [
        "leave",
        "leave deaf",
        "leave again",
        "leave again deaf",
        "wall",
        "wall deaf",
        "wall again",
        "wall again deaf",
        "approval",
        "question",
        "budget",
        "ledger",
    ] {
        let probe = Probe::default();
        let mut limits = Limits::default();
        if mode == "budget" {
            limits.tool_calls = Some(2)
        }
        let mut session = open(mode, &probe, limits)?;
        let outcome = timeout(Duration::from_secs(5), session.run("hi")).await?;
        let events = probe.events.lock().map_err(|_| "events")?;
        let actual = match outcome {
            Ok(reply) => json!({"mode":mode,"text":reply.text,"calls":reply.tool_calls,"events":*events,
                "results":*probe.replies.lock().map_err(|_|"replies")?}),
            Err(Error::Limit { message, .. }) => json!({"mode":mode,"events":*events,"message":message}),
            Err(error) => return Err(error.into()),
        };
        let expected = rows
            .iter()
            .find(|r| r.get("mode") == Some(&json!(mode)))
            .ok_or("fixture")?;
        assert_eq!(&actual, expected, "{mode}");
    }
    Ok(())
}

struct Guard(Probe, Cancel);
impl Drop for Guard {
    fn drop(&mut self) {
        self.0.record(if self.1.reason().is_some() {
            "stopped"
        } else {
            "detached"
        });
    }
}

#[tokio::test(start_paused = true)]
async fn interrupt_releases_the_child_before_the_reader_is_dropped() -> Test {
    for mode in ["drop", "cancel", "deadline"] {
        interrupted(mode).await?;
    }
    Ok(())
}

async fn await_child(run: &mut ai_agent_sdk::Run<'_>, probe: &Probe) -> Test {
    loop {
        tokio::select! {
            biased;
            () = probe.started.notified() => return Ok(()),
            next = run.next() => {next.ok_or("child did not start")??;}
        }
    }
}

async fn interrupted_failure(run: &mut ai_agent_sdk::Run<'_>) -> Test<Error> {
    loop {
        if let Err(error) = run.next().await.ok_or("missing failure")? {
            return Ok(error);
        }
    }
}

async fn interrupted(mode: &str) -> Test {
    let probe = Probe::default();
    let limits = Limits {
        timeout: (mode == "deadline").then_some(Duration::from_millis(100)),
        ..Default::default()
    };
    let mut session = open("wall stop", &probe, limits)?;
    let parent = Cancel::new();
    let mut run = session.stream("hi").with_cancel(parent.clone());
    await_child(&mut run, &probe).await?;
    if mode == "drop" {
        drop(run);
    } else {
        if mode == "cancel" {
            parent.cancel("caller");
        }
        let error = interrupted_failure(&mut run).await?;
        match mode {
            "cancel" => assert!(matches!(error,Error::Cancelled{reason} if reason=="caller")),
            _ => assert!(matches!(error, Error::Limit{code,..} if code=="RUN_TIMEOUT")),
        }
    }
    assert_eq!(
        probe.events.lock().map_err(|_| "events")?.as_slice(),
        ["body", "stopped"],
        "{mode}"
    );
    Ok(())
}
