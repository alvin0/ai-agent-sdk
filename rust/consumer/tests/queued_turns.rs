//! Check which prompt can see input received during a model reply.
use ai_agent_sdk::{
    Agent, Chunk, Content, Event, Finish, Hook, HookEvent, HookOutput, ModelRequest, OutputFormat, TurnEndDecision,
    model_stream, tool,
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, Ordering},
};

type Test = Result<(), Box<dyn std::error::Error>>;
type Requests = Arc<Mutex<Vec<Value>>>;

fn prompt(input: &ModelRequest) -> Value {
    let texts = input
        .messages
        .iter()
        .flat_map(|m| m.blocks())
        .filter_map(|block| match block {
            Content::Text(text) if ["first", "steer", r#"{"done":true}"#].contains(&text) => Some(text),
            _ => None,
        })
        .collect::<Vec<_>>();
    let format = json!(input.output_format);
    json!({"tools":!input.tools.is_empty(),"choice":input.tool_choice,"format":format.get("type"),"texts":texts})
}

fn provider(seen: Requests) -> impl ai_agent_sdk::Model {
    move |input: ModelRequest| {
        let mut log = seen.lock().unwrap_or_else(|e| e.into_inner());
        let text = if log.is_empty() { "first" } else { r#"{"done":true}"# };
        log.push(prompt(&input));
        model_stream([
            Chunk::text_start(0),
            Chunk::delta(0, text),
            Chunk::text_end(0, text),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::Stop),
        ])
    }
}

async fn structured(gated: bool) -> Test {
    let schema = OutputFormat::json_schema(
        "answer",
        json!({"type":"object","properties":{"done":{"type":"boolean"}},
        "required":["done"],"additionalProperties":false}),
    );
    let seen = Requests::default();
    let mut builder = Agent::builder("a")
        .instructions("x")
        .model("p", "gpt-6-luna")
        .tool(tool("t", "t", json!({"type":"object"}), |_: Value, _| async { Ok(1) }))
        .output_format(schema)
        .build()?
        .session()
        .model_provider("p", provider(seen.clone()));
    if gated {
        builder = builder.on_turn_end(|_| std::future::ready(TurnEndDecision::End));
    }
    let mut session = builder.open()?;
    let mut run = session.stream("hi");
    let mut sent = false;
    while let Some(event) = run.next().await {
        if !sent && matches!(event?, Event::TextDelta { .. }) {
            run.inject("steer")?;
            sent = true;
        }
    }
    run.finish().await?;
    assert!(sent);
    let table: Value = serde_json::from_str(include_str!("queued_turns.json"))?;
    let key = if gated { "gated" } else { "structured" };
    let actual = seen.lock().map_err(|_| "prompts")?;
    assert_eq!(table.get(key).and_then(|i| i.get("requests")), Some(&json!(*actual)));
    Ok(())
}

#[tokio::test]
async fn structured_output_handles_the_steer_in_the_final_request() -> Test {
    structured(true).await?;
    structured(false).await
}

#[tokio::test]
async fn a_stop_with_an_empty_reason_does_not_notify_the_caller() -> Test {
    let count = Arc::new(AtomicU32::new(0));
    let stops = count.clone();
    let mut session = Agent::builder("a")
        .instructions("x")
        .model("p", "gpt-6-luna")
        .build()?
        .session()
        .model_provider("p", provider(Requests::default()))
        .lifecycle_hook(Hook::new(HookEvent::Stop), move |_| {
            let output = HookOutput::default();
            let decision = if stops.fetch_add(1, Ordering::SeqCst) == 0 {
                output.block("")
            } else {
                output
            };
            std::future::ready(Ok(decision))
        })
        .open()?;
    let mut run = session.stream("hi");
    let mut messages = 0;
    while let Some(event) = run.next().await {
        if matches!(event?, Event::HookSystemMessage(_) | Event::HookMessage(_)) {
            messages += 1;
        }
    }
    run.finish().await?;
    let table: Value = serde_json::from_str(include_str!("queued_turns.json"))?;
    assert_eq!(
        table.pointer("/empty/stops"),
        Some(&json!(count.load(Ordering::SeqCst)))
    );
    assert_eq!(table.pointer("/empty/messages"), Some(&json!(messages)));
    Ok(())
}

async fn observe_prompt_turns(rewrite: bool, inject: bool) -> Result<Vec<u32>, Box<dyn std::error::Error>> {
    use ai_agent_sdk::UserInput;
    let mut session = Agent::builder("a")
        .instructions("work")
        .model("p", "gpt-6-luna")
        .build()?
        .session()
        .model_provider("p", provider(Requests::default()))
        .lifecycle_hook(Hook::new(HookEvent::UserPromptSubmit), move |input| async move {
            let output = HookOutput::default();
            if rewrite {
                return Ok(output.updated_prompt(format!("new {}", input.prompt.unwrap_or_default())));
            }
            Ok(output)
        })
        .open()?;
    let first = if inject {
        session.inject("a")?;
        UserInput::Pending
    } else {
        UserInput::from("a")
    };
    let mut observed = Vec::new();
    for input in [first, UserInput::from("b")] {
        let mut run = session.stream(input);
        while let Some(event) = run.next().await {
            if let Event::TurnStart { turn } = event? {
                observed.push(turn);
            }
        }
        run.finish().await?;
    }
    Ok(observed)
}

#[tokio::test]
async fn turn_numbers_include_stored_prompt_replacements() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("prompt_row_turns.json"))?;
    for (name, rewrite, inject) in [
        ("queued", true, true),
        ("normal", true, false),
        ("unchanged", false, true),
    ] {
        let events = fixture.get(name).and_then(Value::as_array).ok_or("missing trace")?;
        let starts: Vec<_> = events
            .iter()
            .filter(|event| event.get(0) == Some(&json!("turn-start")))
            .filter_map(|event| event.get(1))
            .collect();
        assert_eq!(json!(observe_prompt_turns(rewrite, inject).await?), json!(starts));
    }
    Ok(())
}
