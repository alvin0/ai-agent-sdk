//! Session-level spill through the same model-visible receipts as 0.1.19.
use ai_agent_sdk::{
    Agent, Chunk, EndReason, Error, Event, Finish, ModelRequest, Session, StoreFuture,
    spill::{MemorySpillStore, SPILL_TOOL_NAME, SpillContext, SpillRecord, SpillSlice, SpillStore},
    tool,
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Clone)]
struct Store {
    memory: MemorySpillStore,
    fails: bool,
    saves: Arc<Mutex<Vec<Value>>>,
}

impl SpillStore for Store {
    fn save(&self, text: String, context: SpillContext) -> StoreFuture<'_, SpillRecord> {
        Box::pin(async move {
            self.saves
                .lock()
                .map_err(|_| Error::host("saves"))?
                .push(json!([text,{"toolName":context.tool_name, "callId":context.call_id}]));
            if self.fails {
                return Err(Error::host("full"));
            }
            self.memory.save(text, context).await
        })
    }
    fn read<'a>(&'a self, key: &'a str, offset: u32, limit: u32) -> StoreFuture<'a, Option<SpillSlice>> {
        self.memory.read(key, offset, limit)
    }
    fn search<'a>(&'a self, key: &'a str, pattern: &'a str, limit: u32) -> StoreFuture<'a, Option<Vec<String>>> {
        self.memory.search(key, pattern, limit)
    }
}

fn response(index: usize, fails: bool) -> Vec<Chunk> {
    let locator = "spill:dump:1";
    let read = |i, id, args| Chunk::tool_call(i, id, SPILL_TOOL_NAME, args);
    let mut calls = match index {
        0 => vec![Chunk::tool_call(0, "a", "dump", json!({}))],
        1 if !fails => vec![
            read(0, "page", json!({"locator":locator,"offset":1.8,"limit":3})),
            read(1, "find", json!({"locator":locator,"pattern":r"^(foo)\1$"})),
            read(2, "gone", json!({"locator":"missing"})),
        ],
        _ => {
            return vec![
                Chunk::text_start(0),
                Chunk::delta(0, "ok"),
                Chunk::text_end(0, "ok"),
                Chunk::usage(5, 2),
                Chunk::Finish(Finish::Stop),
            ];
        }
    };
    calls.extend([Chunk::usage(5, 2), Chunk::Finish(Finish::ToolCalls)]);
    calls
}

fn session(store: Store, names: Value) -> Result<Session, Error> {
    let fails = store.fails;
    let dump = tool("dump", "dump", json!({"type":"object"}), |_: Value, _| async {
        Ok("A🚀β\nfoofoo\nbar\nzoox\nfoofoo\n".to_owned() + &"abcdefghij".repeat(16))
    })
    .max_output_tokens(12);
    let step = AtomicUsize::new(0);
    Agent::builder("a")
        .model("p", "gpt-6-luna")
        .instructions("x")
        .tool(dump)
        .compaction(None)
        .memory(false)
        .build()?
        .session()
        .spill_store(store)
        .model_provider("p", move |req: ModelRequest| {
            let actual: Vec<_> = req.tools.iter().map(|tool| &tool.name).collect();
            assert_eq!(json!(actual), names);
            let chunks = response(step.fetch_add(1, Ordering::SeqCst), fails);
            futures_util::stream::iter(chunks.into_iter().map(Ok))
        })
        .open()
}

async fn compare(row: Value) -> Test {
    let store = Store {
        memory: MemorySpillStore::new(Default::default())?,
        fails: row.get("fails") == Some(&json!(true)),
        saves: Default::default(),
    };
    let mut session = session(store.clone(), row.get("names").ok_or("names")?.clone())?;
    let mut events = Vec::new();
    let mut results = Vec::new();
    let mut run = session.stream("hi");
    while let Some(event) = run.next().await {
        let event = event?;
        if event.kind().starts_with("tool-") {
            events.push(event.kind());
        }
        if let Event::ToolResult { result, .. } = event {
            let receipt = serde_json::to_value(result)?;
            results.push(receipt);
        }
    }
    let answer = run.finish().await?;
    check_report(&row, &answer);
    assert_eq!(row.get("events"), Some(&json!(events)));
    assert_eq!(row.get("results"), Some(&json!(results)));
    assert_eq!(
        row.get("saves"),
        Some(&json!(*store.saves.lock().map_err(|_| "saves")?))
    );
    Ok(())
}

fn check_report(row: &Value, answer: &ai_agent_sdk::Response) {
    let report = &answer.report;
    assert_eq!(row.get("calls"), Some(&json!(report.model_calls)));
    assert_eq!(row.get("tools"), Some(&json!(report.tool_calls)));
    assert_eq!(row.get("tokens"), Some(&json!(report.usage.total_tokens)));
    assert_eq!(row.get("text"), Some(&json!(answer.text)));
    assert!(matches!(answer.reason, EndReason::Completed));
    assert_eq!(row.get("status"), Some(&json!("success")));
    assert!(report.attempts.is_empty());
    assert_eq!(row.get("attempts"), Some(&json!(vec![0; report.model_calls])));
}

#[tokio::test]
async fn save_retrieve_and_fallback_match_the_reference() -> Test {
    for row in serde_json::from_str::<Vec<Value>>(include_str!("spill-flow.json"))? {
        compare(row).await?;
    }
    Ok(())
}

#[tokio::test]
async fn reader_is_reserved_and_can_be_mounted_independently() -> Test {
    use ai_agent_sdk::{Tool, spill::read_spill_tool};
    let store = MemorySpillStore::new(Default::default())?;
    let reference = store
        .save(
            "🚀abcd".into(),
            SpillContext {
                tool_name: "dump".into(),
                call_id: "a".into(),
            },
        )
        .await?;
    let reader = read_spill_tool(store.clone()).page_size(3);
    assert_eq!(reader.schema().name, SPILL_TOOL_NAME);
    assert!(reader.budget().exempt);
    let agent = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .memory(false)
        .tool(reader)
        .build()?;
    let Err(Error::Config { message }) = agent.session().spill_store(store).open() else {
        return Err("expected a reserved-name error".into());
    };
    assert_eq!(
        message,
        r#"tool name "read_tool_output" is reserved by the selected agent mode"#
    );
    read_saved(agent, reference.locator).await
}

async fn read_saved(agent: Agent, locator: String) -> Test {
    let step = AtomicUsize::new(0);
    let mut session = agent
        .session()
        .model_provider("p", move |_: ModelRequest| {
            let chunks = if step.fetch_add(1, Ordering::SeqCst) == 0 {
                vec![
                    Chunk::tool_call(0, "page", SPILL_TOOL_NAME, json!({"locator":locator})),
                    Chunk::usage(5, 2),
                    Chunk::Finish(Finish::ToolCalls),
                ]
            } else {
                response(2, false)
            };
            futures_util::stream::iter(chunks.into_iter().map(Ok))
        })
        .open()?;
    let mut page = None;
    let mut run = session.stream("read");
    while let Some(event) = run.next().await {
        if let Event::ToolResult { result, .. } = event? {
            page = result.value().cloned();
        }
    }
    assert_eq!(
        page,
        Some(json!({"locator":"spill:dump:1","offset":0,"nextOffset":3,"totalChars":5,"text":"🚀ab"}))
    );
    assert_eq!(run.finish().await?.report.tool_calls, 0);
    Ok(())
}

#[derive(Default)]
struct Blocked(Arc<AtomicUsize>);
impl SpillStore for Blocked {
    fn save(&self, _: String, _: SpillContext) -> StoreFuture<'_, SpillRecord> {
        Box::pin(async { Err(Error::host("unexpected save")) })
    }
    fn read<'a>(&'a self, _: &'a str, _: u32, _: u32) -> StoreFuture<'a, Option<SpillSlice>> {
        Box::pin(async { Err(Error::host("unexpected page")) })
    }
    fn search<'a>(&'a self, _: &'a str, _: &'a str, limit: u32) -> StoreFuture<'a, Option<Vec<String>>> {
        let active = self.0.clone();
        Box::pin(async move {
            assert_eq!(limit, 200);
            active.fetch_add(1, Ordering::SeqCst);
            std::future::pending().await
        })
    }
}

#[tokio::test(start_paused = true)]
async fn the_run_deadline_releases_a_pending_search() -> Test {
    let store = Blocked::default();
    let active = store.0.clone();
    let limits = ai_agent_sdk::Limits {
        timeout: Some(std::time::Duration::from_millis(30)),
        ..Default::default()
    };
    let mut session = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .memory(false)
        .limits(limits)
        .build()?
        .session()
        .spill_store(store)
        .model_provider("p", |_: ModelRequest| {
            let args = json!({"locator":"earlier","pattern":"x"});
            futures_util::stream::iter([
                Ok(Chunk::tool_call(0, "read", SPILL_TOOL_NAME, args)),
                Ok(Chunk::usage(5, 2)),
                Ok(Chunk::Finish(Finish::ToolCalls)),
            ])
        })
        .open()?;
    let result = session.run("search").await;
    assert!(matches!(result,Err(Error::Limit{code,..}) if code=="RUN_TIMEOUT"));
    assert_eq!(active.load(Ordering::SeqCst), 1);
    assert_eq!(Arc::strong_count(&active), 2);
    Ok(())
}
