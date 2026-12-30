//! Retained member bills and individual worker settlements from the public team timeline.
use ai_agent_sdk::{
    Agent, Chunk, Content, Error, Finish, ModelRequest, Team, Usage,
    team::{ActivationSource, Delivery, Task, TeamSnapshot, TeamTimelineData, TeamWakeReason},
};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn bill(report: &ai_agent_sdk::team::RunUsageReport) -> Value {
    let mut fields = json!({
        "reported":report.reported(),"coverage":report.coverage(),"authoritative":report.authoritative()
    });
    if let Some(fields) = fields.as_object_mut() {
        if let Some(estimate) = report.estimated() {
            fields.insert("estimated".into(), json!(estimate));
        }
        if let Some(tokens) = report.budget_tokens() {
            fields.insert("budgetTokens".into(), json!(tokens));
        }
    }
    fields
}

fn snapshot(view: TeamSnapshot) -> Value {
    let members = view
        .members
        .iter()
        .map(|row| {
            assert!(!row.agent_id.is_empty());
            assert!(!row.attached_at.is_empty());
            json!({
                "name":row.name,"role":row.role,"status":row.status,"attached":row.attached,
                "runs":row.runs,"activeRuns":row.active_runs,"modelCalls":row.model_calls,
                "usage":row.usage.as_ref().map(bill),
            })
        })
        .collect::<Vec<_>>();
    json!({"schemaVersion":view.schema_version,"depth":view.depth,"members":members})
}

fn reply(first: bool, failed: bool) -> Vec<Result<Chunk, Error>> {
    if first && failed {
        return vec![Err(Error::model("SERVER", "bad"))];
    }
    let (text, tokens) = if first {
        let mut tokens = Usage::new(20, 3);
        tokens.total_tokens = Some(25);
        tokens.cache_read_tokens = Some(8);
        tokens.cache_write_tokens = Some(2);
        tokens.reasoning_tokens = Some(1);
        ("ready", tokens)
    } else {
        ("again", Usage::new(5, 2))
    };
    vec![
        Ok(Chunk::text_end(0, text)),
        Ok(Chunk::Usage(tokens)),
        Ok(Chunk::Finish(Finish::Stop)),
    ]
}

fn settlements(timeline: &mut ai_agent_sdk::team::TeamSubscription, team_id: &str, last: u64) -> Test<Vec<Value>> {
    let mut bills = Vec::new();
    let mut sequence = 0;
    while let Ok(event) = timeline.try_recv() {
        assert_eq!(event.team_id, team_id);
        assert!(event.sequence > sequence && event.sequence <= last);
        sequence = event.sequence;
        if let TeamTimelineData::WorkerSettled {
            member,
            status,
            run_id,
            usage,
        } = &event.data
        {
            let usage = usage.as_ref().and_then(|u| u.report()).ok_or("settled run usage")?;
            assert_eq!(usage.coverage().logical_calls, 1);
            assert_eq!(usage.reported().total_tokens.is_some(), usage.authoritative());
            bills.push(json!({"member":member,"status":status,"usage":bill(usage),"identified":run_id.is_some()}));
        }
    }

    Ok(bills)
}

async fn example(failed: bool) -> Test<Value> {
    let first = AtomicBool::new(true);
    let agent = Agent::builder("lead")
        .model("offline", "gpt-6-luna")
        .compaction(None)
        .build()?;
    let session = agent.session().model_provider("offline", move |_: ModelRequest| {
        stream::iter(reply(first.swap(false, Ordering::SeqCst), failed))
    });
    let team = Team::from_lead(session).open()?;
    let mut timeline = team.subscribe().await?;
    let opened = team.snapshot().await?;
    let worker = team
        .spawn(Task {
            name: "alpha".into(),
            task: "Review".into(),
            ..Task::default()
        })
        .await?;
    assert_eq!(worker.result().await.is_err(), failed);
    let settled = team.snapshot().await?;
    worker.send("again", Delivery::Wake).await?;
    assert_eq!(worker.result().await?.text, "again");
    let woken = team.snapshot().await?;
    team.close_worker(&worker).await?;
    let closed = team.snapshot().await?;
    let bills = settlements(&mut timeline, &opened.team_id, closed.sequence)?;
    let snapshots = [opened, settled, woken, closed].map(snapshot);
    team.close().await?;
    Ok(json!({"failed":failed,"snapshots":snapshots,"bills":bills}))
}

#[tokio::test]
async fn settled_and_retained_bills_match_typescript() -> Test {
    let data: Value = serde_json::from_str(include_str!("team_snapshot.json"))?;
    let rows = data.get("rows").and_then(Value::as_array).ok_or("rows")?;
    for expected in rows {
        let failed = expected.get("failed").and_then(Value::as_bool).ok_or("failed")?;
        assert_eq!(&example(failed).await?, expected);
    }
    Ok(())
}

async fn calls(team: &Team) -> Test<u64> {
    let view = team.snapshot().await?;
    Ok(view.members.first().ok_or("lead")?.model_calls)
}

fn capture(input: &ModelRequest, log: &mut Vec<String>) {
    for block in input.messages.iter().flat_map(|m| m.blocks()) {
        if let Content::Text(text) = block
            && text == "reviewed"
        {
            log.push(text.to_owned());
        }
    }
}

fn wake_sources(events: &mut ai_agent_sdk::team::TeamSubscription) -> Test<Vec<TeamWakeReason>> {
    let mut reasons = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let TeamTimelineData::MemberStarted { member, activation, .. } = &event.data
            && member == "lead"
        {
            let ActivationSource::Woken(reason) = activation.source else {
                return Err("activation".into());
            };
            reasons.push(reason);
        }
    }

    Ok(reasons)
}

#[tokio::test]
async fn explicit_lead_wake_consumes_quiet_input_only_once() -> Test {
    use ai_agent_sdk::model_stream;
    use std::sync::{Arc, Mutex};
    let read = Arc::new(Mutex::new(Vec::new()));
    let items = read.clone();
    let agent = Agent::builder("lead")
        .model("offline", "gpt-6-luna")
        .compaction(None)
        .build()?;
    let session = agent.session().model_provider("offline", move |input: ModelRequest| {
        let mut log = items.lock().unwrap_or_else(|e| e.into_inner());
        capture(&input, &mut log);
        model_stream([Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)])
    });
    let team = Team::from_lead(session).open()?;
    let mut events = team.subscribe().await?;
    assert!(team.wake().await?.is_none());
    let empty = calls(&team).await?;
    team.spawn(Task {
        name: "alpha".into(),
        task: "Go".into(),
        ..Task::default()
    })
    .await?
    .result()
    .await?;
    team.send(("alpha", "lead"), "reviewed", Delivery::Quiet).await?;
    let quiet = calls(&team).await?;
    assert_eq!(team.wake_for(TeamWakeReason::Host).await?.ok_or("reply")?.text, "ok");
    let first = calls(&team).await?;
    assert!(team.wake().await?.is_none());
    let reasons = wake_sources(&mut events)?;
    let done = calls(&team).await?;
    team.close().await?;
    let delivered = read.lock().map_err(|_| "messages")?;
    let data: Value = serde_json::from_str(include_str!("team_snapshot.json"))?;
    let actual =
        json!({"empty":empty,"quiet":quiet,"first":first,"final":done,"delivered":*delivered,"reasons":reasons});
    assert_eq!(&actual, data.get("wake").ok_or("wake")?);
    Ok(())
}
