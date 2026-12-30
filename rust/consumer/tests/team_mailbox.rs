//! Real delivery receipts and retained messages under count and byte pressure.
use ai_agent_sdk::{
    Agent, Chunk, Content, Error, Finish, ModelRequest, Team, UserMessage, model_stream,
    team::{AgentMessage, AgentMessageRecord, Delivery, MailboxOptions, MailboxOverflow, Task, TeamOptions},
};
use serde_json::{Value, json};

fn normalized(value: &str, id: &str) -> String {
    let header = format!("A2A message {id} from ");
    match value.strip_prefix(&header) {
        Some(tail) => format!("A2A message <id> from {tail}"),
        None => value.to_owned(),
    }
}

fn record(row: &AgentMessageRecord) -> Value {
    let text = row
        .content
        .iter()
        .map(|block| match block.view() {
            Content::Text(s) => normalized(s, &row.id),
            _ => String::from("non-text"),
        })
        .collect::<Vec<_>>();
    let delivery = match row.delivery {
        Delivery::Quiet => "quiet",
        Delivery::Wake => "wakeup",
    };
    assert!(!row.team_id.is_empty() && !row.created_at.is_empty());
    json!({"from":row.sender,"to":row.target,"status":row.status,"delivery":delivery,"text":text})
}

fn open(kind: &str) -> Result<Team, Error> {
    let agent = Agent::builder("member")
        .model("offline", "gpt-6-luna")
        .instructions("Review.")
        .compaction(None)
        .build()?;
    let session = || {
        agent.session().model_provider("offline", |_: ModelRequest| {
            model_stream([Chunk::text_end(0, "checked"), Chunk::Finish(Finish::Stop)])
        })
    };
    let mailbox = MailboxOptions {
        max_messages: Some(match kind {
            "reject" => 3,
            "evict" => 2,
            _ => 10,
        }),
        max_mailbox_bytes: Some(if kind == "small" { 300 } else { 65536 }),
        max_message_bytes: Some(if kind == "bytes" { 256 } else { 65536 }),
        overflow: if kind == "reject" {
            MailboxOverflow::Reject
        } else {
            MailboxOverflow::EvictOldest
        },
        ..MailboxOptions::default()
    };
    Team::builder(session(), session())
        .options(TeamOptions {
            mailbox,
            ..TeamOptions::default()
        })
        .open()
}

async fn simulate(kind: &str) -> Result<Value, Error> {
    let team = open(kind)?;
    let task = Task {
        name: "alpha".into(),
        task: "Review".into(),
        ..Task::default()
    };
    team.spawn(task).await?.result().await?;
    let mut answers = Vec::new();
    let blocks = UserMessage::new()
        .text("part one")
        .text("part two")
        .into_message("test")
        .content;
    for message in [
        AgentMessage::from("hi"),
        "📮".repeat(65).into(),
        "bye".into(),
        blocks.into(),
    ] {
        let answer = team.send_message(("lead", "alpha"), message, Delivery::Quiet).await;
        answers.push(match answer {
            Ok(receipt) => {
                assert_eq!(receipt.delivery, Delivery::Quiet);
                assert_eq!(team.messages().await.last().map(|m| &m.id), Some(&receipt.message_id));
                json!([receipt.target, receipt.status, "quiet"])
            }
            Err(Error::Tool { message, .. }) => json!(message),
            Err(other) => return Err(other),
        });
    }
    let history = team.messages().await.iter().map(record).collect::<Vec<_>>();
    team.close().await?;
    Ok(json!({"kind":kind,"answers":answers,"history":history}))
}

#[tokio::test]
async fn retained_mail_and_overflow_match_the_reference() -> Result<(), Box<dyn std::error::Error>> {
    for row in serde_json::from_str::<Vec<Value>>(include_str!("team_mailbox.json"))? {
        let kind = row.get("kind").and_then(Value::as_str).ok_or("kind")?;
        if kind == "wake" {
            assert_eq!(manual_wake().await?, row);
            continue;
        }
        assert_eq!(simulate(kind).await?, row, "{kind}");
    }
    Ok(())
}

async fn manual_wake() -> Result<Value, Box<dyn std::error::Error>> {
    use ai_agent_sdk::team::DEFAULT_MIN_WAIT_TIMEOUT_MS;
    use std::sync::{Arc, Mutex};
    assert_eq!(DEFAULT_MIN_WAIT_TIMEOUT_MS, 10_000);
    let log = Arc::new(Mutex::new(Vec::new()));
    let agent = Agent::builder("member")
        .model("offline", "gpt-6-luna")
        .instructions("Review.")
        .compaction(None)
        .build()?;
    let session = || {
        let log = log.clone();
        agent.session().model_provider("offline", move |input: ModelRequest| {
            let held = input
                .messages
                .iter()
                .flat_map(|m| m.content.iter())
                .filter_map(|b| match b.view() {
                    Content::Text(text) if text == "hold this" => Some(text.to_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            if let Ok(mut entries) = log.lock() {
                entries.push(held);
            }
            model_stream([Chunk::text_end(0, "checked"), Chunk::Finish(Finish::Stop)])
        })
    };
    let team = Team::builder(session(), session()).open()?;
    let worker = team
        .spawn(Task {
            name: "alpha".into(),
            task: "Review".into(),
            ..Task::default()
        })
        .await?;
    worker.result().await?;
    worker.send("hold this", Delivery::Quiet).await?;
    let before = log.lock().map_err(|_| "before")?.len();
    worker.wake().await?;
    worker.result().await?;
    team.close().await?;
    let calls = log.lock().map_err(|_| "calls")?;
    let delivered = calls.iter().flatten().collect::<Vec<_>>();
    Ok(json!({"kind":"wake","before":before,"after":calls.len(),"delivered":delivered}))
}
