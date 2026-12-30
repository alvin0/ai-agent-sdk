//! Registration, selection, conflicts, error policy and ordered messages through public APIs.
use ai_agent_sdk::{
    Agent, Chunk, Error, Event, Finish, Hook, HookEvent, HookFailurePolicy, HookInput, HookOutput, ModelRequest,
    SessionBuilder,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

type Log = Arc<Mutex<Vec<String>>>;
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn push(log: &Log, item: String) -> Result<(), Error> {
    log.lock()
        .map_err(|_| Error::host("record"))
        .map(|mut rows| rows.push(item))
}

fn session_hooks(builder: SessionBuilder, calls: &Log, kind: &'static str) -> SessionBuilder {
    let miss = calls.clone();
    let start = calls.clone();
    let stop = calls.clone();
    builder
        .lifecycle_hook(Hook::new(HookEvent::SessionStart).matcher("resume"), move |_| {
            let calls = miss.clone();
            async move {
                push(&calls, "miss".into())?;
                Ok(HookOutput::default())
            }
        })
        .lifecycle_hook(
            Hook::new(HookEvent::SessionStart).matcher("resume|startup"),
            move |input| {
                let calls = start.clone();
                async move {
                    push(
                        &calls,
                        format!("start:{}", input.subject.as_deref().unwrap_or_default()),
                    )?;
                    Ok(HookOutput::default().system_message("ready"))
                }
            },
        )
        .lifecycle_hook(Hook::new(HookEvent::Stop), move |input| {
            let calls = stop.clone();
            async move {
                push(
                    &calls,
                    format!("stop:{}", input.last_assistant_message.as_deref().unwrap_or_default()),
                )?;
                Ok(if kind == "stop" {
                    HookOutput::default().stop("halt")
                } else {
                    HookOutput::default().system_message("done")
                })
            }
        })
}

async fn decide(kind: &str) -> Result<HookOutput, Error> {
    match kind {
        "timeout" | "timeout-block" => std::future::pending().await,
        "throw" | "throw-block" => Err(Error::host("rejected")),
        "deny" => Ok(HookOutput::default().block("no")),
        "conflict" => Ok(HookOutput::default().updated_prompt("changed")),
        _ => Ok(HookOutput::default().system_message("second")),
    }
}

fn prompt_hooks(builder: SessionBuilder, calls: &Log, kind: &'static str) -> SessionBuilder {
    let first = calls.clone();
    let second = calls.clone();
    let failure = if kind.ends_with("block") {
        HookFailurePolicy::Block
    } else {
        HookFailurePolicy::Ignore
    };
    let hook = Hook::new(HookEvent::UserPromptSubmit);
    let later = hook.clone().timeout(Duration::from_millis(40)).on_failure(failure);
    builder
        .lifecycle_hook(hook, move |input: HookInput| {
            let calls = first.clone();
            async move {
                push(&calls, format!("first:{}", input.prompt.as_deref().unwrap_or_default()))?;
                tokio::task::yield_now().await;
                Ok(HookOutput::default().system_message("first").updated_prompt("clean"))
            }
        })
        .lifecycle_hook(later, move |input| {
            let calls = second.clone();
            async move {
                push(
                    &calls,
                    format!("second:{}", input.prompt.as_deref().unwrap_or_default()),
                )?;
                decide(kind).await
            }
        })
}

fn model(req: ModelRequest, prompts: &Log) -> Result<(), Error> {
    for message in req.messages.iter().filter(|entry| entry.role == "user") {
        for block in message.content.iter().filter(|item| item.kind == "text") {
            let text = block
                .fields
                .get("text")
                .and_then(Value::as_str)
                .ok_or_else(|| Error::host("missing text"))?;
            push(prompts, text.to_owned())?;
        }
    }
    Ok(())
}

async fn scenario(kind: &'static str) -> Test<Value> {
    let calls = Log::default();
    let prompts = Log::default();
    let captured = prompts.clone();
    let builder = Agent::builder("a")
        .model("p", "test")
        .instructions("x")
        .build()?
        .session();
    let builder = session_hooks(builder, &calls, kind);
    let mut session = prompt_hooks(builder, &calls, kind)
        .model_provider("p", move |request: ModelRequest| {
            stream::iter([
                model(request, &captured).map(|_| Chunk::text_end(0, "ok")),
                Ok(Chunk::usage(5, 2)),
                Ok(Chunk::Finish(Finish::Stop)),
            ])
        })
        .open()?;
    let mut run = session.stream("hi");
    let mut messages = Vec::new();
    while let Some(event) = run.next().await {
        if let Ok(Event::HookSystemMessage(message)) = event {
            messages.push(message);
        }
    }
    let outcome = run.finish().await;
    let mut item = json!({"kind":kind,"callbacks":*calls.lock().map_err(|_|"calls")?,
        "prompts":*prompts.lock().map_err(|_|"prompts")?,"messages":messages});
    let result = item.as_object_mut().ok_or("record")?;
    match outcome {
        Ok(answer) => result.insert("text".into(), answer.text.into()),
        Err(Error::Model { message, .. } | Error::Limit { message, .. }) => {
            result.insert("error".into(), message.into())
        }
        Err(error) => result.insert("error".into(), error.to_string().into()),
    };
    Ok(item)
}

#[tokio::test]
async fn matched_handlers_resolve_in_registration_order() -> Test {
    let expected: Vec<Value> = serde_json::from_str(include_str!("lifecycle_admission.json"))?;
    for kind in [
        "pass",
        "deny",
        "conflict",
        "throw",
        "throw-block",
        "timeout",
        "timeout-block",
        "stop",
    ] {
        let row = expected
            .iter()
            .find(|r| r.get("kind") == Some(&json!(kind)))
            .ok_or("case")?;
        let actual = tokio::time::timeout(Duration::from_secs(3), scenario(kind)).await??;
        assert_eq!(&actual, row, "{kind}");
    }
    Ok(())
}

type IdPair = (Option<String>, Option<String>);

fn record_identity(ids: &Mutex<Vec<IdPair>>, input: HookInput) -> Result<HookOutput, Error> {
    let pair = (input.conversation_id, input.run_id);
    ids.lock().map_err(|_| Error::host("ids"))?.push(pair);
    Ok(HookOutput::default())
}

#[tokio::test]
async fn concurrent_prompt_handlers_share_the_admitted_identity() -> Test {
    let ids = Arc::new(Mutex::new(Vec::new()));
    let mut builder = Agent::builder("a")
        .model("p", "test")
        .instructions("x")
        .build()?
        .session();
    for _ in 0..2 {
        let ids = ids.clone();
        builder = builder.lifecycle_hook(Hook::new(HookEvent::UserPromptSubmit), move |input| {
            std::future::ready(record_identity(&ids, input))
        });
    }
    let mut session = builder
        .model_provider("p", |_| {
            stream::iter([Ok(Chunk::text_end(0, "ok")), Ok(Chunk::Finish(Finish::Stop))])
        })
        .open()?;
    session.run("one").await?;
    session.run("two").await?;
    let ids = ids.lock().map_err(|_| "ids")?;
    let [a, b, c, d] = ids.as_slice() else {
        return Err("missing hook invocation".into());
    };
    assert_eq!(a, b);
    assert_eq!(c, d);
    assert_eq!(a.0, c.0);
    assert_ne!(a.1, c.1);
    assert!(a.0.is_some() && a.1.is_some());
    Ok(())
}
