//! Check the candidate outcome, continuation source gate and skip order at a step limit.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, Limits, MessageSource, ModelRequest, TurnEndContext, TurnEndDecision, UserMessage,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
type Log = Arc<Mutex<Vec<Value>>>;
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn review(calls: &Log, name: &str, kind: &str, context: TurnEndContext) -> TurnEndDecision {
    let reason = context.reason.as_ref().map_or("error", |end| end.kind());
    if let Ok(mut log) = calls.lock() {
        log.push(
            json!({"name":name,"canContinue":context.can_continue,"text":context.text,
            "steps":context.steps,"toolCalls":context.tool_calls,"reason":{"kind":reason}}),
        );
    }
    if context.text != "first" {
        return TurnEndDecision::End;
    }
    if kind == "yield" && name == "before" {
        return TurnEndDecision::Yield;
    }
    let target = if kind == "before" { "before" } else { "end" };
    if name != target || kind == "pass" {
        return TurnEndDecision::End;
    }
    let source = if kind == "invalid" {
        MessageSource::User
    } else {
        MessageSource::App {
            producer: "review".into(),
        }
    };
    let input = UserMessage::new().text("more").source(source);
    TurnEndDecision::Continue(vec![Arc::new(input.into_message("review-a"))])
}

fn reply(request: ModelRequest, prompts: &Log) -> Vec<Chunk> {
    let text = request
        .messages
        .iter()
        .filter(|message| message.role == "user")
        .flat_map(|message| message.content.iter())
        .filter(|block| block.kind == "text")
        .filter_map(|block| block.fields.get("text"))
        .collect::<Vec<_>>();
    let first = if let Ok(mut rows) = prompts.lock() {
        rows.push(json!(text));
        rows.len() == 1
    } else {
        false
    };
    let answer = if first { "first" } else { "last" };
    vec![
        Chunk::text_end(0, answer),
        Chunk::usage(5, 2),
        Chunk::Finish(Finish::Stop),
    ]
}

async fn scenario(kind: &'static str) -> Test<Value> {
    let calls = Log::default();
    let before = calls.clone();
    let end = calls.clone();
    let prompts = Log::default();
    let observed = prompts.clone();
    let mut session = Agent::builder("a")
        .model("p", "test")
        .instructions("x")
        .build()?
        .session()
        .limits(Limits {
            steps: Some(if kind == "cap" { 1 } else { 4 }),
            ..Default::default()
        })
        .model_provider("p", move |request: ModelRequest| {
            stream::iter(reply(request, &observed).into_iter().map(Ok))
        })
        .before_completion(move |context| std::future::ready(review(&before, "before", kind, context)))
        .on_turn_end(move |context| std::future::ready(review(&end, "end", kind, context)))
        .open()?;
    let answer = session.run("hi").await;
    let mut item = json!({"kind":kind,"calls":*calls.lock().map_err(|_|"calls")?,
        "prompts":*prompts.lock().map_err(|_|"prompts")?});
    let row = item.as_object_mut().ok_or("record")?;
    match answer {
        Ok(answer) => row.insert("text".into(), answer.text.into()),
        Err(Error::Config { message }) if kind == "invalid" => row.insert("error".into(), message.into()),
        Err(error) => return Err(error.into()),
    };
    Ok(item)
}

#[tokio::test]
async fn completion_and_turn_end_observe_the_same_capacity_and_journal() -> Test {
    let rows: Vec<Value> = serde_json::from_str(include_str!("turn_decisions.json"))?;
    for kind in ["pass", "before", "end", "yield", "cap", "invalid"] {
        let row = rows
            .iter()
            .find(|row| row.get("kind") == Some(&json!(kind)))
            .ok_or("case")?;
        assert_eq!(&scenario(kind).await?, row, "{kind}");
    }
    Ok(())
}
