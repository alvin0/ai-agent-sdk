//! Two accounts behind a single provider must never receive one another's replay state.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, ModelRequest, ReplayBlock, ReplayState, Role, Runtime, runtime::FailoverPolicy,
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

fn member(request: ModelRequest, log: &Mutex<Vec<Value>>) -> Vec<Result<Chunk, Error>> {
    let replay = request
        .messages
        .iter()
        .filter(|message| message.role() == Role::Assistant)
        .map(|message| message.replay_state())
        .collect::<Vec<_>>();
    let text = request.model;
    let mut calls = log.lock().unwrap_or_else(|error| error.into_inner());
    calls.push(json!({"member":text,"replay":replay}));
    if calls.len() == 2 {
        return vec![Err(Error::model("TRANSPORT", "switch"))];
    }
    let state = ReplayState::new(&text).with_blocks(vec![ReplayBlock::signature(format!("fixture-{text}"))]);
    vec![
        Ok(Chunk::text_end(0, text)),
        Ok(Chunk::FinishWithReplay {
            reason: Finish::Stop,
            replay: state,
        }),
    ]
}

#[tokio::test]
async fn only_the_original_member_sees_its_replay() -> Result<(), Box<dyn std::error::Error>> {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let capture = calls.clone();
    let policy = FailoverPolicy::new()
        .member_ids(["main", "spare"])
        .now(|| Duration::from_millis(10))
        .cooldown(|_| Ok(Duration::ZERO));
    let runtime = Runtime::builder()
        .model_provider("shared", move |request: ModelRequest| {
            futures_util::stream::iter(member(request, &capture))
        })
        .failover_with("pool", [("shared", "alpha"), ("shared", "beta")], policy)
        .build()?;
    let agent = Agent::builder("offline")
        .instructions("help")
        .model("pool", "auto")
        .build()?;
    let mut session = runtime.session(&agent).open()?;
    let mut answers = Vec::new();
    for input in ["one", "switch", "back"] {
        answers.push(session.run(input).await?.text);
    }
    runtime.close(Duration::from_secs(1)).await;
    let expected: Value = serde_json::from_str::<Value>(include_str!("routing.json"))?
        .get("replay")
        .cloned()
        .ok_or("missing replay fixture")?;
    let calls = calls.lock().map_err(|_| "poisoned transcript")?;
    assert_eq!(json!({"calls":*calls,"answers":answers}), expected);
    Ok(())
}
