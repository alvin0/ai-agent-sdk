//! Session identity is stable across turns and restore, and private to a team member.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, ModelRequest, SessionBuilder, SessionSnapshot, Team, model_stream, team::Task,
};
use std::sync::{Arc, Mutex};
type Test = Result<(), Box<dyn std::error::Error>>;
type Sessions = Arc<Mutex<Vec<String>>>;

fn builder(ids: &Sessions) -> Result<SessionBuilder, Error> {
    let capture = ids.clone();
    let agent = Agent::builder("client")
        .instructions("Check.")
        .model("p", "gpt-6-luna")
        .build()?;
    Ok(agent.session().model_provider("p", move |r: ModelRequest| {
        let id = r.session_id.as_deref().unwrap_or_default();
        capture.lock().unwrap_or_else(|e| e.into_inner()).push(id.to_owned());
        model_stream([Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)])
    }))
}

#[tokio::test]
async fn session_identity_survives_streaming_and_restore() -> Test {
    let ids = Sessions::default();
    let mut session = builder(&ids)?.open()?;
    session.run("first").await?;
    session.stream("second").finish().await?;
    let snapshot: SessionSnapshot = serde_json::from_slice(&serde_json::to_vec(&session.snapshot()?)?)?;
    builder(&ids)?.restore(snapshot)?.run("third").await?;
    builder(&ids)?.open()?.run("fourth").await?;
    let ids = ids.lock().map_err(|_| "lock")?;
    let [one, two, three, four] = ids.as_slice() else {
        return Err("expected four requests".into());
    };
    assert!(!one.is_empty());
    assert_eq!(one, two);
    assert_eq!(two, three);
    assert_ne!(three, four);
    Ok(())
}

#[tokio::test]
async fn worker_and_lead_identities_are_distinct() -> Test {
    let ids = Sessions::default();
    let team = Team::builder(builder(&ids)?, builder(&ids)?).open()?;
    for name in ["alpha", "beta"] {
        let worker = team
            .spawn(Task {
                name: name.into(),
                task: "Check".into(),
                ..Default::default()
            })
            .await?;
        worker.result().await?;
    }
    team.run("reply").await?;
    team.close().await?;
    let ids = ids.lock().map_err(|_| "lock")?;
    let unique = ids.iter().collect::<std::collections::BTreeSet<_>>();
    assert!(unique.iter().all(|s| !s.is_empty()));
    assert_eq!(unique.len(), 3);
    Ok(())
}
