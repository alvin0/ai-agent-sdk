//! A single compactor keeps per-turn overflow and pressure state across calls.
use ai_agent_sdk::{
    Agent, CONTEXT_WINDOW_EXCEEDED_CODE, Cancel, Chunk, Compaction, CompactionEvent, CompactionStep, ContextCompactor,
    Error, Finish, History, HistoryWrite, Message, ModelRequest,
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;

type Test = Result<(), Box<dyn std::error::Error>>;

struct Case {
    compactor: ContextCompactor,
    journal: History,
    count: Arc<AtomicUsize>,
    events: Arc<Mutex<Vec<Value>>>,
}

fn append(journal: &mut History) -> Result<(), Error> {
    let start = journal.entries().count();
    let texts = ["remember this ".repeat(200), "again ".repeat(120), "keep me".into()];
    for (index, text) in texts.into_iter().enumerate() {
        journal.append(HistoryWrite::user(format!("id-{start}-{index}"), text))?;
    }
    Ok(())
}

fn model(index: usize, auto: bool) -> Vec<Result<Chunk, Error>> {
    if auto && index == 0 {
        return vec![Err(Error::model("SERVER", "unavailable"))];
    }
    let text = match index.saturating_sub(usize::from(auto)) {
        0 => "First.",
        1 => "Second.",
        _ => "Third.",
    };
    vec![
        Ok(Chunk::text_end(0, text)),
        Ok(Chunk::usage(5, 2)),
        Ok(Chunk::Finish(Finish::Stop)),
    ]
}

fn open(auto: bool) -> Result<Case, Error> {
    let mut journal = History::new(Default::default())?;
    append(&mut journal)?;
    let events = Arc::new(Mutex::new(Vec::new()));
    let count = Arc::new(AtomicUsize::new(0));
    let records = events.clone();
    let calls = count.clone();
    let policy = Compaction {
        auto,
        max_input_tokens: Some(500),
        retain_tokens: Some(10),
        compaction_retries: 0,
        teardown_timeout: Duration::from_millis(20),
        max_overflow_retries: 1,
        ..Default::default()
    };
    let compactor = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .instructions("Keep constraints.")
        .memory(false)
        .compaction(Some(policy))
        .build()?
        .session()
        .model_provider("p", move |_: ModelRequest| {
            futures_util::stream::iter(model(calls.fetch_add(1, Ordering::SeqCst), auto))
        })
        .context_compactor()?
        .on_maintenance(move |event: CompactionEvent| {
            let records = records.clone();
            async move {
                let mut item = json!(event);
                item.as_object_mut()
                    .ok_or_else(|| Error::host("event"))?
                    .remove("compactionId");
                records.lock().map_err(|_| Error::host("events"))?.push(item);
                Ok(())
            }
        });
    Ok(Case {
        compactor,
        journal,
        count,
        events,
    })
}

fn context(turn: u32, step: u32) -> CompactionStep {
    CompactionStep {
        turn,
        step,
        timeout: Duration::from_secs(5),
        pinned_messages: vec![Arc::new(Message::user_text("pin", "pin"))],
        cancel: Cancel::new(),
    }
}

impl Case {
    fn inspect(&self) -> Vec<Value> {
        let seqs: Vec<_> = self.journal.surface().map(|node| node.seq).collect();
        vec![
            json!(self.count.load(Ordering::SeqCst)),
            json!(self.journal.entries().count()),
            json!(seqs),
        ]
    }

    async fn before(&mut self, step: u32) -> Result<Vec<Value>, Error> {
        self.compactor.before_step(&mut self.journal, context(1, step)).await?;
        Ok(self.inspect())
    }

    async fn error(&mut self, turn: u32, code: &str, aborted: bool) -> Result<Vec<Value>, Error> {
        let ctx = context(turn, 1);
        if aborted {
            ctx.cancel.cancel("cancelled");
        }
        let error = Error::model(code, "failure");
        let retry = self.compactor.on_request_error(&mut self.journal, ctx, &error).await?;
        let mut row = vec![json!(retry.then_some("retry"))];
        row.extend(self.inspect());
        Ok(row)
    }
}

#[tokio::test]
async fn pressure_cooldown_and_per_turn_overflow_retries_match_the_reference() -> Test {
    let expected: Value = serde_json::from_str(include_str!("pressure.json"))?;
    let mut a = open(true)?;
    let mut steps = vec![];
    for step in 1..=4 {
        steps.push(a.before(step).await?);
    }
    let mut b = open(false)?;
    let code = CONTEXT_WINDOW_EXCEEDED_CODE;
    let mut decisions = vec![
        b.before(1).await?,
        b.error(1, "SERVER", false).await?,
        b.error(1, code, true).await?,
        b.error(1, code, false).await?,
    ];
    append(&mut b.journal)?;
    decisions.push(b.error(1, code, false).await?);
    decisions.push(b.error(2, code, false).await?);
    assert_eq!(expected.get("steps"), Some(&json!(steps)));
    assert_eq!(expected.get("decisions"), Some(&json!(decisions)));
    assert_eq!(
        expected.get("pressure"),
        Some(&json!(*a.events.lock().map_err(|_| "pressure")?))
    );
    assert_eq!(
        expected.get("recovery"),
        Some(&json!(*b.events.lock().map_err(|_| "recovery")?))
    );
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn failed_and_stalled_observers_do_not_undo_the_summary() -> Test {
    let mut c = open(false)?;
    let attempts = Arc::new(AtomicUsize::new(0));
    let observed = attempts.clone();
    c.compactor = c
        .compactor
        .on_maintenance(move |_| broken_observer(observed.fetch_add(1, Ordering::SeqCst)));
    let start = tokio::time::Instant::now();
    let status = c.error(1, CONTEXT_WINDOW_EXCEEDED_CODE, false).await?;
    assert_eq!(json!(status), json!(["retry", 1, 7, [6, 3]]));
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert_eq!(start.elapsed(), Duration::from_millis(20));
    Ok(())
}

async fn broken_observer(invocation: usize) -> Result<(), Error> {
    if invocation == 0 {
        return Err(Error::host("observer failed"));
    }
    std::future::pending().await
}
