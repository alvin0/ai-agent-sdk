//! Checkpoint rejection must not consume an observation's last uncompressed presentation.
use ai_agent_sdk::{
    Agent, Chunk, Content, ContextOptimizer, ContextOptimizerOptions, Error, Event, Finish, Message, ModelRequest,
    Session, StepAction, model_stream, spill::MemorySpillStore, tool,
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

fn log() -> String {
    "a".repeat(1500)
}

mod optimizer_trace;
fn state(messages: &[Arc<Message>]) -> Vec<String> {
    optimizer_trace::state(messages)
}

#[derive(Clone, Default)]
struct Trace(Arc<Mutex<Vec<Value>>>);
impl Trace {
    fn capture(&self, name: Option<&str>, messages: &[Arc<Message>]) {
        let mut row = state(messages);
        if let Some(key) = name {
            row.insert(0, key.into());
        }
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push(json!(row))
    }
    fn rows(&self) -> Value {
        json!(*self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

fn reply(step: usize) -> [Chunk; 3] {
    let item = match step {
        0 => Chunk::tool_call(0, "a", "dump", json!({})),
        1 => Chunk::tool_call(0, "b", "tick", json!({})),
        _ => {
            return [
                Chunk::text_end(0, "ok"),
                Chunk::usage(5, 2),
                Chunk::Finish(Finish::Stop),
            ];
        }
    };
    [item, Chunk::usage(5, 2), Chunk::Finish(Finish::ToolCalls)]
}

fn open(owner: ContextOptimizer, trace: Trace, requests: Trace, fail: bool) -> Result<Session, Error> {
    let before = trace.clone();
    let steps = Arc::new(AtomicUsize::new(0));
    let checkpoints = steps.clone();
    let calls = AtomicUsize::new(0);
    Agent::builder("a")
        .model("p", "gpt-6-luna")
        .instructions("x")
        .compaction(None)
        .tool(tool("dump", "dump", json!({"type":"object"}), |_: Value, _| async {
            Ok(log())
        }))
        .tool(tool("tick", "tick", json!({"type":"object"}), |_: Value, _| async {
            Ok("ok".to_owned())
        }))
        .build()?
        .session()
        .context_optimizer(owner)
        .before_step(move |ctx| {
            before.capture(Some("before"), &ctx.messages);
            let second = steps.fetch_add(1, Ordering::SeqCst) == 1;
            async move {
                if second && !fail {
                    StepAction::Replace(ctx.messages.into_iter().take(1).collect())
                } else {
                    StepAction::Proceed
                }
            }
        })
        .before_model_request(move |request| {
            trace.capture(Some("checkpoint"), &request.messages);
            let second = checkpoints.load(Ordering::SeqCst) == 2;
            async move {
                if fail && second {
                    Err(Error::host("store unavailable"))
                } else {
                    Ok(())
                }
            }
        })
        .model_provider("p", move |request: ModelRequest| {
            requests.capture(None, &request.messages);
            model_stream(reply(calls.fetch_add(1, Ordering::SeqCst)))
        })
        .open()
}

#[tokio::test]
async fn application_edits_and_failed_checkpoints_preserve_exposure_order() -> Result<(), Box<dyn std::error::Error>> {
    for case in serde_json::from_str::<Vec<Value>>(include_str!("checkpoint.json"))? {
        check_case(case).await?;
    }
    Ok(())
}

async fn check_case(case: Value) -> Result<(), Box<dyn std::error::Error>> {
    let fail = case.get("mode") == Some(&json!("fail"));
    let owner = ContextOptimizer::new(
        MemorySpillStore::new(Default::default())?,
        ContextOptimizerOptions {
            full_requests: 1,
            observation_threshold_bytes: 600,
            summary_bytes: 300,
            ..Default::default()
        },
    )?;
    let trace = Trace::default();
    let requests = Trace::default();
    let mut session = open(owner.clone(), trace.clone(), requests.clone(), fail)?;
    let mut run = session.stream("hi");
    let mut text = String::new();
    while let Some(event) = run.next().await {
        if let Ok(Event::AssistantText(answer)) = event {
            text.push_str(&answer);
        }
    }
    let first = match run.finish().await {
        Ok(reply) => {
            assert!(case.get("failure").is_none());
            reply.text
        }
        Err(Error::Model { code, message, .. }) => {
            assert_eq!(case.get("failure"), Some(&json!({"code":code,"message":message})));
            text
        }
        Err(error) => return Err(error.into()),
    };
    if fail {
        session.run("again").await?;
    }
    assert_eq!(case.get("first"), Some(&json!(first)));
    assert_eq!(case.get("requests"), Some(&requests.rows()));
    assert_eq!(case.get("effects"), Some(&trace.rows()));
    assert_eq!(case.get("metrics"), Some(&json!(owner.metrics())));
    Ok(())
}

fn has_revision(request: &ModelRequest) -> bool {
    request
        .messages
        .iter()
        .flat_map(|m| m.blocks())
        .any(|block| matches!(block, Content::Text(s) if s == "Current rules"))
}

#[tokio::test]
async fn the_checkpoint_and_the_model_share_resolved_sections() -> Result<(), Error> {
    use ai_agent_sdk::context::{ContextSection, ContextSectionState};
    let section = ContextSection::new("revision", |_| async {
        Ok(Some(ContextSectionState::new("one", "Current rules")))
    });
    let owner = ContextOptimizer::new(MemorySpillStore::new(Default::default())?, Default::default())?;
    let calls = Arc::new(AtomicUsize::new(0));
    let before = calls.clone();
    let mut session = Agent::builder("combined")
        .model("p", "gpt-6-luna")
        .instructions("prompt")
        .build()?
        .session()
        .context_optimizer(owner)
        .context_section(section)
        .before_model_request(move |request| {
            assert!(has_revision(&request));
            assert_eq!(before.fetch_add(1, Ordering::SeqCst), 0);
            async { Ok(()) }
        })
        .model_provider("p", move |request: ModelRequest| {
            assert!(has_revision(&request));
            assert_eq!(calls.fetch_add(1, Ordering::SeqCst), 1);
            model_stream(reply(2))
        })
        .open()?;
    session.run("go").await?;
    Ok(())
}
