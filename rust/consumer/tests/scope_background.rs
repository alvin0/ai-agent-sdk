//! A late handler belongs to the caller's scope, not to the short-lived direct session.
use ai_agent_sdk::{
    Agent, Chunk, Finish, History, HistoryWrite, Hook, HookEvent, HookOutput, ModelRequest, model_stream, run_agent,
};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::sync::Notify;

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn prompt() -> Test<History> {
    let mut history = History::new(Default::default())?;
    history.append(HistoryWrite::user("prompt", "hi"))?;
    Ok(history)
}

async fn delayed(first: bool, ready: Arc<Notify>, finished: Arc<Notify>) -> Result<HookOutput, ai_agent_sdk::Error> {
    let reply = HookOutput::default();
    if first {
        ready.notified().await;
        finished.notify_one();
        return Ok(reply.additional_context("reported later"));
    }
    Ok(reply)
}

#[tokio::test]
async fn a_late_answer_survives_in_its_scope_and_is_delivered_once() -> Test {
    let count = Arc::new(AtomicUsize::new(0));
    let release = Arc::new(Notify::new());
    let returned = Arc::new(Notify::new());
    let (calls, ready, finished) = (count.clone(), release.clone(), returned.clone());
    let hook = Hook::new(HookEvent::UserPromptSubmit).background(true);
    let agent = Agent::builder("a").model("p", "gpt-6-luna").build()?;
    let mut owner = agent
        .session()
        .lifecycle_hook(hook, move |_| {
            let (ready, finished) = (ready.clone(), finished.clone());
            let first = calls.fetch_add(1, Ordering::Relaxed) == 0;
            delayed(first, ready, finished)
        })
        .model_provider("p", |_: ModelRequest| model_stream([]))
        .open()?;
    let scope = owner.lifecycle_scope();
    let observed = Arc::new(Mutex::new(Vec::new()));
    for i in 0..3 {
        let seen = observed.clone();
        let builder =
            agent
                .session()
                .lifecycle_scope(scope.clone())
                .model_provider("p", move |request: ModelRequest| {
                    let added = json!(request.messages).to_string().contains("reported later");
                    seen.lock().unwrap_or_else(|e| e.into_inner()).push(added);
                    model_stream([Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)])
                });
        run_agent(builder, prompt()?)?.finish().await.0?;
        if i == 0 {
            release.notify_one();
            tokio::time::timeout(Duration::from_secs(2), returned.notified()).await?;
        }
    }
    owner.close().await?;
    let actual = json!({"count":count.load(Ordering::Relaxed),"observed":*observed.lock().map_err(|_|"events")?});
    let expected: Value = serde_json::from_str(include_str!("scope_background.json"))?;
    assert_eq!(actual, expected);
    Ok(())
}

#[tokio::test]
async fn resetting_the_owner_retires_outstanding_work_from_both_calls() -> Test {
    let (posted, mut signals) = tokio::sync::mpsc::unbounded_channel();
    let agent = Agent::builder("a").model("p", "gpt-6-luna").build()?;
    let mut owner = agent
        .session()
        .model_provider("p", |_: ModelRequest| model_stream([]))
        .lifecycle_hook(Hook::new(HookEvent::UserPromptSubmit).background(true), move |input| {
            let _ = posted.send(input.cancel);
            std::future::pending()
        })
        .open()?;
    let scope = owner.lifecycle_scope();
    let invoke = || {
        let direct = agent
            .session()
            .lifecycle_scope(scope.clone())
            .model_provider("p", |_: ModelRequest| {
                model_stream([Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)])
            });
        run_agent(direct, prompt()?).map_err(Into::into)
    };
    let left: Test<_> = invoke();
    let right: Test<_> = invoke();
    let (a, b) = tokio::join!(left?.finish(), right?.finish());
    assert_eq!(a.0?.text, "ok");
    assert_eq!(b.0?.text, "ok");
    let both = [signals.try_recv()?, signals.try_recv()?];
    assert!(both.iter().all(|signal| signal.reason().is_none()));
    owner.reset().await?;
    for signal in both {
        tokio::time::timeout(Duration::from_secs(2), signal.cancelled()).await?;
    }
    owner.close().await?;
    Ok(())
}
