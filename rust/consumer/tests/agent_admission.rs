//! Identity, visible model settings and conversation generation.
use ai_agent_sdk::{Agent, AgentBuilder, Chunk, Error, Finish, FunctionTool, ModelRequest, tool};
use futures_util::stream;
use serde_json::{Value, json};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn base() -> AgentBuilder {
    Agent::builder("Desk_1-a")
        .instructions("Explain.")
        .model("p", "gpt-6-luna")
}

fn function() -> FunctionTool {
    tool("t", "Tool", json!({"type":"object"}), |_: Value, _| async {
        Ok(json!(1))
    })
}

fn invalid<T>(result: Result<T, Error>) -> Test<String> {
    Ok(result.err().ok_or("accepted invalid configuration")?.to_string())
}

fn model(_: ModelRequest) -> impl futures_util::Stream<Item = Result<Chunk, Error>> {
    stream::iter([Ok(Chunk::Finish(Finish::Stop))])
}

#[tokio::test]
async fn public_validation_and_session_configuration() -> Test {
    let mut errors = Vec::new();
    for item in [
        base().id("9desk"),
        base().id("desk.a"),
        base().instructions(" "),
        base().instructions(""),
        base().name(" "),
        base().description("  "),
        base().model(" ", "gpt-6-luna"),
        base().model("p", " "),
        base().effort(" "),
        base().max_steps(0),
        base().max_tool_calls(0),
        base().max_tokens(0),
        base().context_window(0),
        base().tool(function()).tool(function()),
    ] {
        errors.push(invalid(item.build())?);
    }
    let agent = base().tool(function()).max_tokens(512).effort("high").build()?;
    let create = || agent.session().model_provider("p", model);
    for id in [String::from(" "), "😃".repeat(129)] {
        errors.push(invalid(create().conversation_id(id).open())?);
    }
    let mut session = create().conversation_id(" desk A ").open()?;
    let identity = session.conversation_id().ok_or("id")?.to_owned();
    let system = session.system_instructions(Some("Current context"))?;
    let call = session.call_config().with_max_tokens(128)?;
    assert_eq!(
        session
            .effective_catalog()
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>(),
        ["t"]
    );
    let restored = create().restore(session.snapshot()?)?;
    session.reset().await?;
    let view = json!({
        "errors":errors,"identity":identity,"restored":restored.conversation_id(),"system":system,
        "rotated":session.conversation_id()!=Some(identity.as_str()),
        "call":{"provider":call.provider(),"model":call.model(),
            "reasoningEffort":call.reasoning_effort(),"maxTokens":call.max_tokens()}
    });
    assert_eq!(
        view,
        serde_json::from_str::<Value>(include_str!("agent_admission.json"))?
    );
    Ok(())
}
