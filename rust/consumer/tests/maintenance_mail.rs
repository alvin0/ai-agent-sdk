//! Mail and compaction share the session transcript, including during a summary request.
use ai_agent_sdk::{
    Agent, Chunk, Compaction, Content, Error, Finish, Hook, HookEvent, HookOutput, ModelRequest, SessionBuilder, Team,
    model_stream,
    team::{Delivery, Task},
};
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::Notify;

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Prompts = Arc<Mutex<Vec<Vec<String>>>>;

fn messages(request: &ModelRequest) -> Vec<String> {
    request
        .messages
        .iter()
        .flat_map(|msg| msg.blocks())
        .filter_map(|block| {
            if let Content::Text(s) = block {
                Some(s.to_owned())
            } else {
                None
            }
        })
        .collect()
}

fn answer(text: &str) -> [Chunk; 3] {
    [
        Chunk::text_end(0, text),
        Chunk::usage(5, 2),
        Chunk::Finish(Finish::Stop),
    ]
}

fn session(id: &str, prompts: Prompts) -> Result<SessionBuilder, Error> {
    let agent = Agent::builder(id)
        .model("p", "gpt-6-luna")
        .instructions("Work.")
        .context_window(5000)
        .compaction(Some(Compaction {
            retain_tokens: Some(20),
            summarization_provider: Some("summary".into()),
            summarization_model: Some("abridge".into()),
            ..Default::default()
        }))
        .build()?;
    Ok(agent.session().model_provider("p", move |request: ModelRequest| {
        let mut seen = prompts.lock().unwrap_or_else(|err| err.into_inner());
        seen.push(messages(&request));
        let text = if seen.len() == 1 {
            "context to keep ".repeat(1500)
        } else {
            "done".into()
        };
        model_stream(answer(&text))
    }))
}

async fn deliver() -> Test {
    let prompts = Prompts::default();
    let (started, release) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let (writing, resume) = (started.clone(), release.clone());
    let worker = session("worker", prompts.clone())?.model_provider("summary", move |_: ModelRequest| {
        writing.notify_one();
        let wait = resume.clone();
        stream::once(async move {
            wait.notified().await;
            model_stream(answer("brief"))
        })
        .flatten()
    });
    let lead =
        session("lead", Prompts::default())?.model_provider("summary", |_: ModelRequest| model_stream(answer("brief")));
    let team = Team::builder(lead, worker).open()?;
    let worker = team
        .spawn(Task {
            name: "alpha".into(),
            task: "read".into(),
            ..Task::default()
        })
        .await?;
    worker.result().await?;
    worker.send("again", Delivery::Wake).await?;
    started.notified().await;
    let received = worker.send("please verify", Delivery::Wake).await;
    release.notify_one();
    received?;
    worker.result().await?;
    team.close().await?;
    let flags = prompts
        .lock()
        .map_err(|_| "prompts")?
        .iter()
        .map(|step| step.iter().any(|line| line.contains("please verify")))
        .collect::<Vec<_>>();
    let fixture: Value = serde_json::from_str(include_str!("maintenance_mail.json"))?;
    assert_eq!(fixture.get("worker"), Some(&json!({"receipt":"sent","prompts":flags})));
    Ok(())
}

#[tokio::test]
async fn a_worker_takes_mail_while_compacting() -> Test {
    tokio::time::timeout(Duration::from_secs(5), deliver()).await?
}

#[tokio::test]
async fn pre_compact_joins_nonempty_instructions() -> Test {
    let prompts = Prompts::default();
    let tail = prompts.clone();
    let mut builder = session("plain", Prompts::default())?.model_provider("summary", move |request: ModelRequest| {
        tail.lock().unwrap_or_else(|e| e.into_inner()).push(messages(&request));
        model_stream(answer("brief"))
    });
    for point in ["first point", "", "second point"] {
        builder = builder.lifecycle_hook(Hook::new(HookEvent::PreCompact), move |_| {
            std::future::ready(Ok(HookOutput::default().custom_instructions(point)))
        });
    }
    let mut session = builder.open()?;
    session.run("read").await?;
    session.run("last request").await?;
    let fixture: Value = serde_json::from_str(include_str!("maintenance_mail.json"))?;
    let seen = prompts.lock().map_err(|_| "prompts")?;
    let suffix = seen
        .iter()
        .flatten()
        .find_map(|s| s.split_once("first point"))
        .ok_or("instructions")?
        .1;
    assert_eq!(fixture.pointer("/auto/tail"), Some(&json!(suffix)));
    Ok(())
}

#[tokio::test]
async fn input_during_pressure_is_outside_the_replaced_prefix() -> Test {
    let prompts = Prompts::default();
    let mut session = session("plain", prompts.clone())?
        .model_provider("summary", |_: ModelRequest| model_stream(answer("brief")))
        .open()?;
    let fixture: Value = serde_json::from_str(include_str!("maintenance_mail.json"))?;
    session.inject("context to keep ".repeat(1500))?;
    let mut reader = session.stream("last request");
    let mut receipts = Vec::new();
    while let Some(event) = reader.next().await {
        if matches!(event?, ai_agent_sdk::Event::CompactionStart { .. }) {
            receipts.push(reader.inject("please verify")?);
            receipts.push(reader.inject(ai_agent_sdk::UserMessage::new().text("also check"))?);
        }
    }
    reader.finish().await?;
    let seen = prompts.lock().map_err(|_| "prompts")?;
    let texts = seen
        .iter()
        .map(|request| {
            request
                .iter()
                .filter(|s| ["last request", "please verify", "also check"].contains(&s.as_str()))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    assert_eq!(fixture.pointer("/auto/receipts"), Some(&json!(receipts)));
    assert_eq!(fixture.pointer("/auto/messages"), Some(&json!(texts)));
    Ok(())
}
