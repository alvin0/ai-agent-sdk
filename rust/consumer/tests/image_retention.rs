//! Paired session and restore traces from upgrade-image-retention.spec.ts.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, Image, ImagePersistence, ImageRetention, ModelRequest, Role, SessionBuilder,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test = Result<(), Box<dyn std::error::Error>>;
type Trace = Arc<Mutex<Vec<Value>>>;

fn chunks(step: usize) -> Vec<Chunk> {
    let mut items = Vec::new();
    let (index, text) = match step {
        1 => {
            items.push(Chunk::image(0, Image::base64("image/png", "YQ==")));
            items.push(Chunk::image(1, Image::base64("image/png", "Yg==")));
            (2, "pictures")
        }
        2 => (0, "second"),
        3 => (0, "third"),
        _ => (0, "resume"),
    };
    if step != 1 {
        items.extend([Chunk::text_start(index), Chunk::delta(index, text)]);
    }
    items.extend([
        Chunk::text_end(index, text),
        Chunk::usage(5, 2),
        Chunk::Finish(Finish::Stop),
    ]);
    items
}

fn open(requests: Trace, policy: ImageRetention) -> Result<SessionBuilder, Error> {
    Ok(Agent::builder("a")
        .model("p", "gpt-6-luna")
        .memory(false)
        .instructions("x")
        .compaction(None)
        .build()?
        .session()
        .image_retention(policy)
        .model_provider("p", move |request: ModelRequest| {
            let blocks: Vec<_> = request
                .messages
                .iter()
                .filter(|m| m.role() == Role::Assistant)
                .flat_map(|m| m.content.iter())
                .collect();
            let mut calls = requests.lock().unwrap_or_else(|e| e.into_inner());
            calls.push(json!(blocks));
            futures_util::stream::iter(chunks(calls.len()).into_iter().map(Ok))
        }))
}

fn policy(row: &Value, observed: Trace) -> ImageRetention {
    let mut policy = ImageRetention::new(1);
    if row.get("persist") == Some(&json!("drop-pruned")) {
        policy = policy.persist(ImagePersistence::DropPruned);
    }
    if row.get("custom") == Some(&Value::Bool(true)) {
        policy = policy.placeholder(move |info| {
            observed.lock().unwrap_or_else(|e| e.into_inner()).push(json!(info));
            Some("omitted".to_string())
        });
    }
    policy
}

async fn report(session: &mut ai_agent_sdk::Session, prompt: &str, events: &mut Vec<String>) -> Result<Value, Error> {
    let mut run = session.stream(prompt);
    while let Some(event) = run.next().await {
        events.push(event?.kind().to_string());
    }
    let reply = run.finish().await?;
    assert_eq!(reply.reason.kind(), "completed");
    Ok(
        json!({"text":reply.text,"status":"success","calls":reply.report.model_calls,
           "attempts":reply.report.attempts.len(),"total":reply.report.usage.total_tokens}),
    )
}

async fn execute(row: &Value, requests: Trace, info: Trace) -> Test {
    let policy = policy(row, info);
    let mut session = open(requests.clone(), policy.clone())?.open()?;
    let mut events = Vec::new();
    let mut reports = Vec::new();
    for prompt in ["paint", "again", "once more"] {
        reports.push(report(&mut session, prompt, &mut events).await?);
    }
    assert_eq!(row.get("stats"), Some(&json!(session.image_retention_stats()?)));
    let snapshot = serde_json::to_string(&session.snapshot()?)?;
    assert_eq!(row.get("saved"), Some(&json!(snapshot.contains("YQ=="))));
    let mut restored = open(requests, policy)?.restore(serde_json::from_str(&snapshot)?)?;
    assert_eq!(row.get("before"), Some(&json!(restored.image_retention_stats()?)));
    reports.push(report(&mut restored, "resume", &mut events).await?);
    assert_eq!(row.get("after"), Some(&json!(restored.image_retention_stats()?)));
    assert_eq!(row.get("events"), Some(&json!(events)));
    assert_eq!(row.get("reports"), Some(&json!(reports)));
    Ok(())
}

#[tokio::test]
async fn persisted_and_projected_retention_match_across_restore() -> Test {
    for row in serde_json::from_str::<Vec<Value>>(include_str!("images.json"))? {
        let requests = Trace::default();
        let info = Trace::default();
        execute(&row, requests.clone(), info.clone()).await?;
        assert_eq!(
            row.get("requests"),
            Some(&json!(*requests.lock().map_err(|_| "requests")?))
        );
        assert_eq!(row.get("info"), Some(&json!(*info.lock().map_err(|_| "info")?)));
    }
    Ok(())
}

#[test]
fn a_window_above_the_public_maximum_is_refused_at_open() -> Test {
    let upper = ai_agent_sdk::MAX_IMAGE_RETENTION_KEEP_LATEST;
    let policy = ImageRetention::new(upper + 1);
    let Err(Error::Config { message }) = open(Trace::default(), policy)?.open() else {
        return Err("expected a retention configuration error".into());
    };
    assert_eq!(message, "imageRetention.keepLatest must be an integer from 0 to 100000");
    Ok(())
}
