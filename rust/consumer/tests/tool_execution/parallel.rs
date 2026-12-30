use super::{Chunk, Error, Finish, ModelRequest, Test, Value, json};
use ai_agent_sdk::{Agent, Event, Limits, ToolContext, tool};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU32, Ordering},
};

#[derive(Default)]
struct Activity {
    active: AtomicU32,
    maximum: AtomicU32,
    exclusive: AtomicBool,
    started: Mutex<Vec<String>>,
}

impl Activity {
    async fn invoke(&self, id: String) -> Result<u32, Error> {
        let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        assert!(!self.exclusive.load(Ordering::SeqCst));
        if id == "x" {
            assert_eq!(active, 1);
            self.exclusive.store(true, Ordering::SeqCst);
        }
        self.maximum.fetch_max(active, Ordering::SeqCst);
        self.started.lock().map_err(|_| Error::host("log"))?.push(id.clone());
        // Like setImmediate in the fixture, wait for the runtime to get control again.
        // A yield alone can resume on a sibling start in the same poll.
        tokio::spawn(async {}).await.map_err(|_| Error::host("turn"))?;
        self.active.fetch_sub(1, Ordering::SeqCst);
        if id == "x" {
            self.exclusive.store(false, Ordering::SeqCst);
        }
        if id == "b" {
            return Err(Error::tool("missing"));
        }
        Ok(1)
    }
}

fn batch() -> Vec<Chunk> {
    let mut rows = Vec::new();
    for (index, id) in (0..).zip(["a", "b", "c", "x", "d"]) {
        let name = if id == "x" { "solo" } else { "read" };
        rows.push(Chunk::tool_call(index, id, name, json!({})));
    }
    rows.extend([Chunk::usage(5, 2), Chunk::Finish(Finish::ToolCalls)]);
    rows
}

async fn exercise(limit: u32) -> Test<Value> {
    let activity = Arc::new(Activity::default());
    let register = |name: &'static str| {
        let log = activity.clone();
        tool(
            name,
            name,
            json!({"type":"object"}),
            move |_: Value, call: ToolContext| {
                let log = log.clone();
                async move { log.invoke(call.call_id).await }
            },
        )
    };
    let first = AtomicBool::new(true);
    let mut session = Agent::builder("agent")
        .model("example", "offline")
        .tool(register("read").parallel())
        .tool(register("solo"))
        .build()?
        .session()
        .limits(Limits {
            parallel: Some(limit),
            ..Limits::default()
        })
        .model_provider("example", move |_: ModelRequest| {
            let rows = if first.swap(false, Ordering::SeqCst) {
                batch()
            } else {
                vec![
                    Chunk::text_end(0, "ok"),
                    Chunk::usage(5, 2),
                    Chunk::Finish(Finish::Stop),
                ]
            };
            futures_util::stream::iter(rows.into_iter().map(Ok))
        })
        .open()?;
    let mut run = session.stream("run");
    let mut results = Vec::new();
    while let Some(event) = run.next().await {
        if let Event::ToolResult { id, result } = event? {
            results.push((id, result.is_error()));
        }
    }
    let reply = run.finish().await?;
    let started = activity.started.lock().map_err(|_| "log")?;
    assert_eq!(activity.active.load(Ordering::SeqCst), 0);
    Ok(
        json!({"limit":limit,"maximum":activity.maximum.load(Ordering::SeqCst),"started":*started,
        "results":results,"text":reply.text}),
    )
}

pub(super) async fn compare() -> Test {
    let recorded: Value = serde_json::from_str(include_str!("../tool_execution.json"))?;
    let mut cases = Vec::new();
    for limit in 1..=3 {
        cases.push(exercise(limit).await?)
    }
    assert_eq!(recorded.get("parallel"), Some(&json!(cases)));
    Ok(())
}
