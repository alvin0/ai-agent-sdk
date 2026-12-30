//! A team's shared memory postdates the 0.1.19 baseline. Also covered by team-shared-memory.spec.ts.
use ai_agent_sdk::{
    Agent, Chunk, Content, Finish, ModelRequest, Team,
    team::{ManagedMemoryKind as Kind, ManagedMemoryNote as Note, Task, TeamMemoryOptions, TeamOptions},
};
use futures_util::stream;
use serde_json::json;
use std::sync::{Arc, Mutex};

type Test = Result<(), Box<dyn std::error::Error>>;

fn reply(request: ModelRequest, seen: &Mutex<Vec<Vec<String>>>) -> Vec<Chunk> {
    let text = request
        .messages
        .iter()
        .flat_map(|m| m.blocks())
        .filter_map(|part| match part {
            Content::Text(s) => Some(s.to_owned()),
            _ => None,
        })
        .collect::<Vec<_>>();
    let write = request.system.contains("managed worker 'alpha'") && !text.iter().any(|s| s.contains("Latency 40 ms"));
    assert!(request.tools.iter().any(|t| t.name == "memory_note"));
    seen.lock().unwrap_or_else(|e| e.into_inner()).push(text);
    if write {
        let args = json!({"kind":"fact","id":"latency","text":"Latency 40 ms"});
        vec![
            Chunk::tool_call(0, "a", "memory_note", args),
            Chunk::Finish(Finish::ToolCalls),
        ]
    } else {
        vec![Chunk::text_end(0, "done"), Chunk::Finish(Finish::Stop)]
    }
}

fn open(capture: Arc<Mutex<Vec<Vec<String>>>>) -> Result<Team, ai_agent_sdk::Error> {
    let lead = Agent::builder("lead")
        .model("offline", "gpt-6-luna")
        .instructions("Lead.")
        .compaction(None)
        .build()?;
    let session = lead.session().model_provider("offline", move |req| {
        stream::iter(reply(req, &capture).into_iter().map(Ok))
    });
    let memory = TeamMemoryOptions {
        seed: vec![Note::new(Kind::Constraint, "Stay offline").id("network")],
        max_items: Some(2),
        max_injected_chars: Some(240),
        ..Default::default()
    };
    Team::from_lead(session)
        .options(TeamOptions {
            memory: Some(memory),
            ..Default::default()
        })
        .open()
}

#[tokio::test]
async fn note_is_reprojected_with_author_and_cannot_overfill_team_memory() -> Test {
    let log = Arc::new(Mutex::new(Vec::new()));
    let team = open(log.clone())?;
    let task = Task {
        name: "alpha".into(),
        task: "Measure".into(),
        ..Default::default()
    };
    let worker = team.spawn(task).await?;
    assert_eq!(worker.result().await?.text, "done");
    let before = team.memory().await?;
    let [seed, fact] = before.as_slice() else {
        return Err("expected two notes".into());
    };
    assert_eq!(seed.author, "/root");
    assert_eq!(fact.author, "/root/alpha");
    assert_eq!(fact.kind, Kind::Fact);
    assert!(fact.pinned);
    let err = team
        .consolidate_memory(|_| async { Ok(Note::new(Kind::Fact, "Overflow")) })
        .await;
    assert_eq!(err.err().ok_or("limit")?.to_string(), "team memory capacity reached");
    team.consolidate_memory(|rows| async move {
        assert_eq!(rows, before);
        Ok(Note::new(Kind::Decision, "Verified offline").id("latency"))
    })
    .await?;
    assert_eq!(team.run("Report").await?.text, "done");
    team.close().await?;
    let log = log.lock().map_err(|_| "log")?;
    let [worker, next, lead] = log.as_slice() else {
        return Err("expected three requests".into());
    };
    assert!(worker.iter().any(|s| s.contains("Stay offline")));
    assert!(
        next.iter()
            .any(|s| s.contains("[fact /root/alpha latency] Latency 40 ms"))
    );
    assert!(
        lead.iter()
            .any(|s| s.contains("[decision /root latency] Verified offline"))
    );
    Ok(())
}
