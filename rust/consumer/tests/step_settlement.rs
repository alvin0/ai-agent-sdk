//! Effects at step boundaries, compared with the shared 0.1.19 fixture.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, Hook, HookData, HookEvent, HookOutput, MessageSource, ModelRequest, UserMessage,
    model_stream,
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, Ordering},
};

type Test = Result<(), Box<dyn std::error::Error>>;

fn on_notice(input: ai_agent_sdk::HookInput, log: &Mutex<Vec<Value>>) -> Result<HookOutput, Error> {
    let HookData::Notification {
        notification_type,
        message,
    } = input.data()
    else {
        return Err(Error::host("unexpected hook"));
    };
    log.lock()
        .map_err(|_| Error::host("observer"))?
        .push(json!([notification_type, message]));
    Ok(HookOutput::default().stop("stop"))
}

#[tokio::test]
async fn notification_stop_waits_for_each_visible_reminder() -> Test {
    let expected: Value = serde_json::from_str(include_str!("step_settlement.json"))?;
    let log = Arc::new(Mutex::new(Vec::<Value>::new()));
    let heard = log.clone();
    let calls = Arc::new(AtomicU32::new(0));
    let sent = calls.clone();
    let mut session = Agent::builder("a")
        .model("p", "test")
        .instructions("x")
        .build()?
        .session()
        .model_provider("p", move |_: ModelRequest| {
            sent.fetch_add(1, Ordering::Relaxed);
            model_stream([Chunk::Finish(Finish::Stop)])
        })
        .lifecycle_hook(Hook::new(HookEvent::Notification), move |input| {
            std::future::ready(on_notice(input, &heard))
        })
        .open()?;
    for (producer, text) in [("tool-loop-step-guard", "one"), ("tool-loop-token-guard", "two")] {
        let source = MessageSource::App {
            producer: producer.into(),
        };
        session.inject(UserMessage::new().source(source).text(text))?;
    }
    let error = session.run("hi").await.err().ok_or("warning did not stop generation")?;
    let (code, message) = match error {
        Error::Model { code, message, .. } | Error::Hook { code, message } => (code, message),
        other => return Err(other.into()),
    };
    let notices = log.lock().map_err(|_| "observer")?;
    let result = json!([*notices, code, message, calls.load(Ordering::Relaxed)]);
    assert_eq!(Some(&result), expected.get("warnings"));
    Ok(())
}

#[tokio::test]
async fn unknown_image_estimate_still_checks_pressure() -> Test {
    use ai_agent_sdk::{Cancel, Compaction, CompactionStep, History, HistoryWrite, Image};
    use std::time::Duration;
    let mut history = History::new(Default::default())?;
    history.append(HistoryWrite::user("old", "text ".repeat(800)))?;
    history.append(HistoryWrite::user("now", "hi"))?;
    let mut pinned = UserMessage::new()
        .image(Image::base64("image/png", "AAAA"))
        .into_message("image");
    let image = pinned.content.first_mut().ok_or("missing image")?;
    image.fields.insert("detail".to_owned(), json!("bad"));
    let step = CompactionStep {
        turn: 1,
        step: 1,
        timeout: Duration::from_secs(5),
        pinned_messages: vec![Arc::new(pinned)],
        cancel: Cancel::new(),
    };
    let policy = Compaction {
        auto: true,
        retain_tokens: Some(10),
        max_input_tokens: Some(500),
        compaction_retries: 0,
        summarization_provider: Some("p".into()),
        summarization_model: Some("summary".into()),
        ..Default::default()
    };
    let calls = Arc::new(Mutex::new(Vec::new()));
    let sent = calls.clone();
    let mut compactor = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .instructions("Test")
        .compaction(Some(policy))
        .build()?
        .session()
        .model_provider("p", move |request: ModelRequest| {
            sent.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(request.model);
            model_stream([Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)])
        })
        .context_compactor()?;
    compactor.before_step(&mut history, step).await?;
    let expected: Value = serde_json::from_str(include_str!("step_settlement.json"))?;
    let calls = calls.lock().map_err(|_| "requests")?;
    assert_eq!(calls.len(), 1);
    assert_eq!(expected.pointer("/bad/0/0"), Some(&json!(calls.first())));
    Ok(())
}
