//! A custom provider retains its signed reasoning alongside the tool call.
use ai_agent_sdk::{
    Agent, Chunk, Error, Event, Finish, ModelRequest, ReasoningBlock, ReasoningKind, ReplayBlock, ReplayState, Role,
    SessionBuilder, SessionSnapshot, tool,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test = Result<(), Box<dyn std::error::Error>>;
type Requests = Arc<Mutex<Vec<Value>>>;

fn signed(aligned: bool) -> Vec<Chunk> {
    let mut blocks = vec![ReplayBlock::signature("one")];
    if aligned {
        blocks.push(ReplayBlock::signature("two"));
    }
    let replay = ReplayState::new("antigravity").with_blocks(blocks);
    assert_eq!(replay.protocol(), Some("antigravity"));
    assert_eq!(
        replay
            .blocks()
            .and_then(|b| b.first())
            .and_then(ReplayBlock::thought_signature),
        Some("one")
    );
    let kind = ReasoningKind::Content;
    let block = ReasoningBlock::new("check", kind).with_thought_signature("one");
    vec![
        Chunk::ReasoningStart(3),
        Chunk::ReasoningDelta {
            index: 3,
            text: "check".into(),
            kind,
        },
        Chunk::ReasoningEnd { index: 3, block },
        Chunk::tool_call(1, "ask", "t", json!({})),
        Chunk::FinishWithReplay {
            reason: Finish::ToolCalls,
            replay,
        },
    ]
}

fn builder(requests: &Requests, aligned: bool) -> Result<SessionBuilder, Error> {
    let agent = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .instructions("test")
        .tool(tool("t", "t", json!({"type":"object"}), |_: Value, _| async {
            Ok(Value::from(1))
        }))
        .build()?;
    let capture = requests.clone();
    Ok(agent.session().model_provider("p", move |r: ModelRequest| {
        let previous = r.messages.iter().find(|m| m.role() == Role::Assistant);
        let chunks = if let Some(message) = previous {
            let entry = json!({"replay":message.replay_state(), "blocks":message.content});
            capture.lock().unwrap_or_else(|e| e.into_inner()).push(entry);
            vec![Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)]
        } else {
            signed(aligned)
        };
        futures_util::stream::iter(chunks.into_iter().map(Ok))
    }))
}

fn record(event: &Event, events: &mut Vec<Value>) {
    match event {
        Event::ReasoningDelta { index, text, kind } => {
            assert_eq!(*index, 3);
            events.push(json!([event.kind(), text, kind]));
        }
        Event::AssistantReasoning { text, kind } => events.push(json!([event.kind(), text, kind])),
        _ => {}
    }
}

#[tokio::test]
async fn envelope_alignment_and_streamed_reasoning_match_the_binding() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("reasoning.json"))?;
    let mut cases = Vec::new();
    for aligned in [true, false] {
        let requests = Requests::default();
        let mut session = builder(&requests, aligned)?.open()?;
        let mut events = Vec::new();
        let mut run = session.stream("lookup");
        while let Some(event) = run.next().await {
            let event = event?;
            record(&event, &mut events);
        }
        run.finish().await?;
        let snapshot: SessionSnapshot = serde_json::from_slice(&serde_json::to_vec(&session.snapshot()?)?)?;
        builder(&requests, aligned)?.restore(snapshot)?.run("again").await?;
        let inputs = requests.lock().map_err(|_| "requests")?;
        cases.push(json!({"events":events,"requests":*inputs}));
    }
    assert_eq!(Value::Array(cases), fixture);
    Ok(())
}
