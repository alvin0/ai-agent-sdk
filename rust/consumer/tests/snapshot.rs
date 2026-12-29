//! Scenario 7. Save one conversation and resume it with new host resources.
mod common;

use ai_agent_sdk::{Agent, Error, ModelRequest, Role, SessionBuilder, SessionSnapshot};
use common::{QUESTION, Test, answer, helper, request_view};

fn conversation(agent: &Agent) -> SessionBuilder {
    agent
        .session()
        .model_provider("mock", |_| futures_util::stream::iter(answer().into_iter().map(Ok)))
}

#[tokio::test]
async fn checkpoint_round_trip_uses_the_rebound_provider() -> Test {
    let agent = helper().build()?;
    let mut original = conversation(&agent).open()?;
    original.run(QUESTION).await?;
    let snapshot = original.snapshot()?;
    assert_eq!(snapshot.agent_id(), "helper");
    let persisted = serde_json::to_string(&snapshot)?;
    let saved: SessionSnapshot = serde_json::from_str(&persisted)?;
    let mut restored = agent
        .session()
        .model_provider("mock", |request: ModelRequest| {
            assert!(request.messages.iter().any(|message| message.role() == Role::Assistant));
            let view = request_view(request).to_string();
            assert!(view.contains(QUESTION));
            assert!(view.contains("21 C"));
            assert!(view.contains("Tomorrow?"));
            futures_util::stream::iter(answer().into_iter().map(Ok))
        })
        .restore(saved)?;
    assert!(restored.last_report().is_none());
    assert_eq!(
        serde_json::to_value(restored.snapshot()?)?,
        serde_json::to_value(&snapshot)?
    );
    let count = original.history().len();
    assert_eq!(count, restored.history().len());
    assert_eq!(restored.run("Tomorrow?").await?.text, "21 C");
    assert!(restored.history().len() > count);
    assert_eq!(original.history().len(), count);
    assert_eq!(conversation(&agent).restore(snapshot)?.history().len(), count);
    Ok(())
}

#[tokio::test]
async fn a_snapshot_cannot_cross_agents_or_silently_discard_memory() -> Test {
    let agent = helper().memory(true).build()?;
    let other = Agent::builder("other")
        .model("mock", "m-1")
        .instructions("Help.")
        .build()?;
    let mut session = conversation(&agent).open()?;
    session.run(QUESTION).await?;
    let saved = session.snapshot()?;
    assert!(matches!(
        conversation(&other).restore(saved.clone()),
        Err(Error::Config { .. })
    ));
    assert!(matches!(
        conversation(&agent).memory(false).restore(saved.clone()),
        Err(Error::Config { .. })
    ));
    let mut damaged = serde_json::to_value(saved)?;
    let sequence = damaged
        .pointer_mut("/history/entries/0/seq")
        .ok_or_else(|| std::io::Error::other("no first row"))?;
    *sequence = 0_u64.into();
    let saved: SessionSnapshot = serde_json::from_value(damaged)?;
    assert!(matches!(conversation(&agent).restore(saved), Err(Error::Config { .. })));
    Ok(())
}
