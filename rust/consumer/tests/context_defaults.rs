//! Agent-level context defaults, session overrides and one-run overlays.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, ModelRequest, SessionBuilder,
    context::{
        CONTEXT_SECTION_ID_PATTERN, CONTEXT_SECTION_INVALID, ContextSection, ContextSectionState,
        MAX_CONTEXT_SECTION_TEXT_BYTES,
    },
    model_stream,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Log = Arc<Mutex<Vec<Value>>>;
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn section(id: &'static str, text: &'static str, trace: &Log) -> ContextSection {
    let log = trace.clone();
    ContextSection::new(id, move |input| {
        let log = log.clone();
        async move {
            let row = json!([
                id,
                text,
                input.scope.agent_id,
                input.scope.conversation_id,
                input.step,
                input.cancel.reason().is_some()
            ]);
            log.lock().map_err(|_| Error::host("trace"))?.push(row);
            Ok(Some(ContextSectionState::new("one", text)))
        }
    })
}

fn session(agent: &Agent, requests: &Log) -> SessionBuilder {
    let log = requests.clone();
    agent.session().model_provider("p", move |request: ModelRequest| {
        if let Ok(mut rows) = log.lock() {
            rows.push(json!(request.system.as_ref()));
        }
        model_stream([Chunk::Finish(Finish::Stop)])
    })
}

#[tokio::test]
async fn definition_order_survives_session_overrides_and_overlay_is_not_persistent() -> Test {
    let trace = Log::default();
    let requests = Log::default();
    let agent = Agent::builder("a")
        .model("p", "test")
        .instructions("Focus.")
        .context_section(section("a", "alpha", &trace))
        .context_section(section("b", "before", &trace))
        .build()?;
    let mut first = session(&agent, &requests)
        .conversation_id("one")
        .context_section(section("c", "last", &trace))
        .context_section(section("b", "after", &trace))
        .open()?;
    let mut invalid = Vec::new();
    for text in ["  ".to_owned(), "👍".repeat(16385)] {
        let Err(Error::Limit { code, message }) = first.stream("invalid").with_additional_instructions(text) else {
            return Err("expected invalid instructions".into());
        };
        invalid.push(json!([code, message]));
    }
    first
        .stream("go")
        .with_additional_instructions("  HOST OVERLAY\nKeep bytes!  ")?
        .finish()
        .await?;
    let saved = serde_json::to_string(&first.snapshot()?)?.contains("HOST OVERLAY");
    first.run("next").await?;
    first.close().await?;
    let mut peer = session(&agent.to_builder().build()?, &requests)
        .conversation_id("two")
        .open()?;
    peer.run("go").await?;
    peer.close().await?;
    let trace = trace.lock().map_err(|_| "trace")?.clone();
    let systems = requests.lock().map_err(|_| "requests")?.clone();
    let expected: Value = serde_json::from_str(include_str!("context_defaults.json"))?;
    assert_eq!(
        json!({"trace":trace,"systems":systems,"saved":saved,"invalid":invalid,
        "pattern":CONTEXT_SECTION_ID_PATTERN,"code":CONTEXT_SECTION_INVALID,
        "limit":MAX_CONTEXT_SECTION_TEXT_BYTES}),
        expected
    );
    Ok(())
}
