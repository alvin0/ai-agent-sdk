//! Session lifetime and model hooks compared with the TypeScript SDK.
use ai_agent_sdk::{Agent, Chunk, Error, Finish, Hook, HookEvent, HookInput, HookOutput, ModelRequest};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn detail(input: &Value) -> String {
    [
        "/source",
        "/loadReason",
        "/reason",
        "/reason/kind",
        "/error/code",
        "/error/message",
        "/fromModel",
        "/toModel",
    ]
    .into_iter()
    .filter_map(|path| input.pointer(path)?.as_str())
    .collect::<Vec<_>>()
    .join(":")
}

fn record(calls: &Mutex<Vec<Value>>, input: HookInput, kind: &str) -> Result<HookOutput, Error> {
    let fields = serde_json::to_value(input.data()).map_err(|error| Error::host(error.to_string()))?;
    let call = json!([
        input.event,
        detail(&fields),
        input.conversation_id.is_some(),
        input.run_id.is_some(),
        input.turn,
        input.step
    ]);
    calls.lock().map_err(|_| Error::host("record"))?.push(call);
    let reply = HookOutput::default();
    match (kind, input.event) {
        ("deny", HookEvent::PreModelSwitch) => Ok(reply.decide(ai_agent_sdk::HookDecision::Deny).with_reason("veto")),
        ("block", HookEvent::PreModelSwitch) => Ok(reply.block("keep")),
        ("end-error", HookEvent::SessionEnd) => Err(Error::host("cleanup")),
        ("refuse", HookEvent::UserPromptSubmit) => Ok(reply.stop("bye")),
        _ => Ok(reply),
    }
}

fn status<T>(result: Result<T, Error>) -> Value {
    match result {
        Ok(_) => json!("success"),
        // The TypeScript adapter returns a failed model result, whereas Rust returns its model error.
        Err(Error::Model { code, message, .. }) if code == "SERVER" && message == "bad" => {
            json!("error")
        }
        Err(Error::Hook { code, message }) => json!(["error", code, message]),
        Err(error) => json!(error.to_string()),
    }
}

fn closed<T>(result: Result<T, Error>) -> String {
    result.map_or_else(|error| error.to_string(), |_| "ok".into())
}

async fn scenario(kind: &'static str) -> Test<Value> {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let first = AtomicBool::new(kind == "failure");
    let mut builder = Agent::builder("a")
        .instructions("x")
        .model("p", "test")
        .build()?
        .session()
        .model_provider("p", move |_: ModelRequest| {
            if first.swap(false, Ordering::Relaxed) {
                stream::iter(vec![Err(Error::model("SERVER", "bad"))])
            } else {
                stream::iter(vec![Ok(Chunk::text_end(0, "ok")), Ok(Chunk::Finish(Finish::Stop))])
            }
        });
    for event in HookEvent::all() {
        let log = calls.clone();
        builder = builder.lifecycle_hook(Hook::new(*event), move |input| {
            std::future::ready(record(&log, input, kind))
        });
    }
    let mut session = builder.open()?;
    let mut outcomes = Vec::new();
    if kind != "unused" {
        outcomes.push(status(session.run("hi").await));
    }
    if kind == "reset" {
        session.reset().await?;
    }
    if matches!(kind, "reset" | "switch" | "block" | "deny" | "failure") {
        let mut run = session.stream("next");
        if kind != "reset" {
            run = run.with_model("p", "second")?;
        }
        outcomes.push(status(run.finish().await));
        outcomes.push(status(session.run("hi").await));
    }
    session.close().await?;
    session.close().await?;
    let late = [
        closed(session.run("late").await),
        closed(session.snapshot()),
        closed(session.reset().await),
    ];
    let log = calls.lock().map_err(|_| "record")?;
    Ok(json!({"kind":kind,"status":outcomes,"calls":*log,"closed":late}))
}

#[tokio::test]
async fn each_session_generation_ends_once_and_remembers_the_last_model() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("lifecycle_end.json"))?;
    let expected = fixture.get("runs").and_then(Value::as_array).ok_or("runs")?;
    for kind in [
        "unused",
        "close",
        "reset",
        "switch",
        "block",
        "deny",
        "failure",
        "refuse",
        "end-error",
    ] {
        let value = scenario(kind).await?;
        assert_eq!(
            Some(&value),
            expected.iter().find(|item| item.get("kind") == Some(&json!(kind))),
            "{kind}"
        );
    }
    Ok(())
}

async fn messages(reject: bool) -> Test<Vec<Value>> {
    use ai_agent_sdk::Event;
    let mut builder = Agent::builder("a")
        .instructions("x")
        .model("p", "test")
        .build()?
        .session()
        .model_provider("p", |_: ModelRequest| {
            ai_agent_sdk::model_stream([Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)])
        })
        .hook_message_events(true);
    for (event, text) in [
        (HookEvent::SessionStart, "starting"),
        (HookEvent::UserPromptSubmit, "prompt"),
        (HookEvent::Stop, "done"),
        (HookEvent::SessionEnd, "ended"),
    ] {
        builder = builder.lifecycle_hook(Hook::new(event), move |_| {
            let output = HookOutput::default().system_message(text);
            let decision = if event == HookEvent::UserPromptSubmit && reject {
                output.stop("hold")
            } else {
                output
            };
            std::future::ready(Ok(decision))
        });
    }
    let mut session = builder.open()?;
    let mut stream = session.stream("hi");
    let mut messages = Vec::new();
    while let Some(event) = stream.next().await {
        if let Ok(Event::HookMessage(item)) = event {
            messages.push(json!([
                item.hook_event_name,
                item.message,
                !item.conversation_id.is_empty(),
                !item.run_id.is_empty(),
                item.turn,
                item.step
            ]));
        }
    }
    assert_eq!(stream.finish().await.is_err(), reject);
    Ok(messages)
}

#[tokio::test]
async fn rejection_and_success_keep_system_message_identity() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("lifecycle_end.json"))?;
    let actual = [messages(false).await?, messages(true).await?];
    assert_eq!(Some(&json!(actual)), fixture.get("messages"));
    Ok(())
}

#[tokio::test]
async fn dropping_reset_cancels_the_ended_generations_hooks() -> Test {
    let (send, mut receive) = tokio::sync::mpsc::unbounded_channel();
    let blocked = Arc::new(tokio::sync::Notify::new());
    let wait = blocked.clone();
    let mut session = Agent::builder("a")
        .model("p", "test")
        .build()?
        .session()
        .model_provider("p", |_: ModelRequest| {
            ai_agent_sdk::model_stream([Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)])
        })
        .lifecycle_hook(Hook::new(HookEvent::SessionStart).background(true), move |input| {
            let _ = send.send(input.cancel);
            std::future::pending()
        })
        .lifecycle_hook(Hook::new(HookEvent::SessionEnd), move |_| {
            wait.notify_one();
            std::future::pending()
        })
        .open()?;
    assert_eq!(session.run("first").await?.text, "ok");
    let original = receive.try_recv()?;
    assert!(original.reason().is_none());
    tokio::select! {
        ()=blocked.notified()=>{},
        result=session.reset()=>return Err(format!("reset finished early {result:?}").into()),
    }
    tokio::time::timeout(std::time::Duration::from_secs(2), original.cancelled()).await?;
    assert_eq!(session.run("second").await?.text, "ok");
    assert!(receive.try_recv()?.reason().is_none());
    Ok(())
}

#[tokio::test]
async fn reset_opens_a_distinct_conversation_for_requests_and_hooks() -> Test {
    let ids = Arc::new(Mutex::new(Vec::new()));
    let log = ids.clone();
    let mut session = Agent::builder("a")
        .instructions("x")
        .model("p", "test")
        .build()?
        .session()
        .model_provider("p", |_: ModelRequest| {
            stream::iter(vec![Ok(Chunk::text_end(0, "ok")), Ok(Chunk::Finish(Finish::Stop))])
        })
        .lifecycle_hook(Hook::new(HookEvent::SessionStart), move |input| {
            if let Ok(mut rows) = log.lock() {
                rows.push(input.conversation_id.clone());
            }
            std::future::ready(Ok(HookOutput::default()))
        })
        .open()?;
    session.run("first").await?;
    let before = serde_json::to_value(session.snapshot()?)?;
    session.reset().await?;
    session.run("second").await?;
    let after = serde_json::to_value(session.snapshot()?)?;
    let old = before.get("sessionId").and_then(Value::as_str).ok_or("old identity")?;
    let new = after.get("sessionId").and_then(Value::as_str).ok_or("new identity")?;
    assert_ne!(old, new);
    assert_eq!(json!(*ids.lock().map_err(|_| "lock")?), json!([old, new]));
    Ok(())
}
