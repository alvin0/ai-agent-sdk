//! Online context optimization controls model requests without rewriting the conversation.
use ai_agent_sdk::{
    Agent, Chunk, ContextOptimizer, ContextOptimizerOptions, Error, EvidenceInput, EvidenceLine, EvidenceReducer,
    EvidenceStatus, Finish, LogInfo, Message, ModelRequest, ProposedEvidence, Session, StepAction,
    diagnostic_line_numbers, model_stream, spill::MemorySpillStore, tool,
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

type Test = Result<(), Box<dyn std::error::Error>>;

fn log() -> String {
    "build 🌏\n".repeat(240) + "FAIL demo.ts:3\nline missing\nexit 1"
}

mod optimizer_trace;
fn results(messages: &[Arc<Message>]) -> Vec<String> {
    optimizer_trace::state(messages)
}

#[derive(Clone, Default)]
struct Trace(Arc<Mutex<Vec<Value>>>);

impl Trace {
    fn add(&self, item: Value) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push(item)
    }
    fn event(&self, key: &str, messages: &[Arc<Message>]) {
        let mut body = vec![key.to_owned()];
        body.extend(results(messages));
        self.add(json!(body));
    }
    fn rows(&self) -> Value {
        json!(*self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

fn propose(input: EvidenceInput, wrong: bool) -> Result<ProposedEvidence, Error> {
    let ids = diagnostic_line_numbers(&input.text)?;
    let mut lines = Vec::new();
    for line in std::iter::once(1).chain(ids) {
        let offset = usize::try_from(line.saturating_sub(1)).map_err(|_| Error::host("line"))?;
        let text = input
            .text
            .lines()
            .nth(offset)
            .ok_or_else(|| Error::host("line"))?
            .to_owned();
        lines.push(EvidenceLine { line, text });
    }
    Ok(ProposedEvidence {
        status: if wrong { EvidenceStatus::Pass } else { input.status },
        lines,
    })
}

fn optimizer(trace: Trace, mode: &str) -> Result<ContextOptimizer, Error> {
    let options = ContextOptimizerOptions {
        full_requests: 2,
        observation_threshold_bytes: 600,
        summary_bytes: 300,
        reduction_threshold_bytes: 500,
        ..Default::default()
    };
    let preview = mode == "preview";
    let wrong = mode == "wrong";
    let records = trace.clone();
    let reducer = EvidenceReducer::new(move |input| {
        records.add(json!([
            "reduce",
            input.status,
            input.required_lines,
            input.cancel.reason().is_some(),
            input.text == log()
        ]));
        async move { propose(input, wrong) }
    });
    Ok(
        ContextOptimizer::new(MemorySpillStore::new(Default::default())?, options)?
            .log(move |name, text| {
                trace.add(json!(["log", name, text == log()]));
                (!preview).then_some(LogInfo {
                    status: EvidenceStatus::Fail,
                    required_lines: vec![1],
                })
            })
            .reducer(reducer),
    )
}

fn reply(step: usize) -> [Chunk; 3] {
    let call = match step {
        0 => Chunk::tool_call(0, "a", "dump", json!({})),
        1 => Chunk::tool_call(0, "b", "tick", json!({})),
        2 => Chunk::tool_call(0, "c", "tick", json!({})),
        3 => Chunk::tool_call(
            0,
            "d",
            "read_tool_output",
            json!({"locator":"spill:dump:1","offset":6,"limit":4}),
        ),
        _ => {
            return [
                Chunk::text_end(0, "ok"),
                Chunk::usage(5, 2),
                Chunk::Finish(Finish::Stop),
            ];
        }
    };
    [call, Chunk::usage(5, 2), Chunk::Finish(Finish::ToolCalls)]
}

fn session(owner: ContextOptimizer, trace: Trace, requests: Trace) -> Result<Session, Error> {
    let step = AtomicUsize::new(0);
    let before = trace.clone();
    let agent = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .instructions("x")
        .compaction(None)
        .tool(tool("dump", "dump", json!({"type":"object"}), |_: Value, _| async {
            Ok(log())
        }))
        .tool(tool("tick", "tick", json!({"type":"object"}), |_: Value, _| async {
            Ok("ok".to_owned())
        }))
        .tool(owner.retrieval_tool())
        .build()?;
    agent
        .session()
        .context_optimizer(owner)
        .before_step(move |ctx| {
            before.event("before", &ctx.messages);
            async { StepAction::Proceed }
        })
        .before_model_request(move |ctx| {
            trace.event("checkpoint", &ctx.messages);
            async { Ok(()) }
        })
        .model_provider("p", move |request: ModelRequest| {
            requests.add(json!(results(&request.messages)));
            model_stream(reply(step.fetch_add(1, Ordering::SeqCst)))
        })
        .open()
}

#[tokio::test]
async fn exposure_is_counted_after_a_checkpoint_and_reduction_runs_once() -> Test {
    let cases: Vec<Value> = serde_json::from_str(include_str!("observations.json"))?;
    for row in cases {
        let mode = row.get("mode").and_then(Value::as_str).ok_or("mode")?;
        let trace = Trace::default();
        let requests = Trace::default();
        let owner = optimizer(trace.clone(), mode)?;
        let mut run = session(owner.clone(), trace.clone(), requests.clone())?;
        let result = run.run("hi").await?;
        assert_eq!(row.get("text"), Some(&json!(result.text)));
        assert_eq!(row.get("effects"), Some(&trace.rows()));
        assert_eq!(row.get("raw"), Some(&json!(results(run.history()))));
        assert_eq!(row.get("requests"), Some(&requests.rows()));
        assert_eq!(row.get("metrics"), Some(&json!(owner.metrics())));
    }
    Ok(())
}
