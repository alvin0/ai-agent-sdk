//! Permission notifications use the lifecycle decision, including when an interceptor revises it.
use ai_agent_sdk::{
    Agent, ApprovalAnswer, Chunk, Finish, Hook, HookDecision, HookEvent, HookOutput, ModelRequest, PermissionDecision,
    ToolDecision, ToolInterceptor, tool,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test = Result<(), Box<dyn std::error::Error>>;
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<&'static str>>>);

impl Log {
    fn record(&self, item: &'static str) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push(item);
    }
}

fn model(req: ModelRequest) -> impl futures_util::Stream<Item = Result<Chunk, ai_agent_sdk::Error>> {
    let done = req
        .messages
        .iter()
        .flat_map(|msg| msg.content.iter())
        .any(|b| b.kind == "tool-result");
    let chunks = if done {
        [
            Chunk::text_end(0, "ok"),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::Stop),
        ]
    } else {
        [
            Chunk::tool_call(0, "a", "t", json!({})),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::ToolCalls),
        ]
    };
    ai_agent_sdk::model_stream(chunks)
}

async fn permission(kind: &'static str, table: &Value) -> Test {
    let log = Log::default();
    let (review, request, notice, broker) = (log.clone(), log.clone(), log.clone(), log.clone());
    let gate = ToolInterceptor::default()
        .before(|_| std::future::ready(ToolDecision::Ask("check".into())))
        .permission(move |_| {
            review.record("interceptor");
            std::future::ready(match kind {
                "rewrite" => PermissionDecision::Revise(json!({"n":2})),
                "grant" => PermissionDecision::Allow,
                "deny" => PermissionDecision::Deny(None),
                _ => PermissionDecision::Abstain,
            })
        });
    let mut session = Agent::builder("a")
        .instructions("x")
        .model("p", "gpt-6-luna")
        .tool(tool("t", "t", json!({"type":"object"}), |_: Value, _| async { Ok(1) }))
        .build()?
        .session()
        .model_provider("p", model)
        .interceptor(gate)
        .approve(move |_| {
            broker.record("broker");
            std::future::ready(ApprovalAnswer::Allow)
        })
        .lifecycle_hook(Hook::new(HookEvent::PermissionRequest), move |_| {
            request.record("request");
            let output = HookOutput::default();
            std::future::ready(Ok(if kind == "rewrite" {
                output.decide(HookDecision::Allow)
            } else {
                output
            }))
        })
        .lifecycle_hook(
            Hook::new(HookEvent::Notification).matcher("approval-pending"),
            move |input| {
                if input.turn.is_some() && input.step.is_some() {
                    notice.record("approval-pending");
                } else {
                    notice.record("missing-position");
                }
                std::future::ready(Ok(HookOutput::default()))
            },
        )
        .open()?;
    session.run("hi").await?;
    let seen = log.0.lock().map_err(|_| "permission log")?;
    assert_eq!(
        table.get(kind).and_then(|v| v.get("log")),
        Some(&json!(*seen)),
        "{kind}"
    );
    Ok(())
}

#[tokio::test]
async fn lifecycle_permission_decides_whether_to_notify_before_interceptors() -> Test {
    let table: Value = serde_json::from_str(include_str!("tool_notices.json"))?;
    for kind in ["grant", "deny", "rewrite", "broker"] {
        permission(kind, &table).await?;
    }
    Ok(())
}

use ai_agent_sdk::{PostToolDecision, ToolResult};

async fn provenance(mode: &'static str, expected: &Value) -> Test {
    let values = Arc::new(Mutex::new(Vec::new()));
    let rendered = values.clone();
    let call = tool("t", "t", json!({"type":"object"}), move |_: Value, _| async move {
        if matches!(mode, "plain" | "timeout") {
            std::future::pending::<()>().await;
        }
        Ok(7)
    })
    .timeout(std::time::Duration::from_millis(40))
    .meta(move |value, args| {
        let mut log = rendered.lock().ok()?;
        log.push(json!(value));
        args.is_object()
            .then(|| serde_json::Map::from_iter([("server".into(), json!("x"))]))
    });
    let results = Arc::new(Mutex::new(Vec::new()));
    let after = results.clone();
    let mut review = ToolInterceptor::default().after(move |answer| {
        let item = json!({"code":answer.result.error().map(|e| &e.code), "meta":answer.result.meta()});
        after.lock().unwrap_or_else(|e| e.into_inner()).push(item);
        std::future::ready(PostToolDecision::Accept)
    });
    if mode != "plain" {
        review = review.around(move |_, next| async move {
            if mode == "timeout" {
                return next.await;
            }
            if mode == "replace" {
                let _ = next.await?;
            }
            let failure = ToolResult::failed("TOOL_FAILED", "no")?;
            Ok(if mode == "preset" {
                failure.with_meta(serde_json::Map::from_iter([("server".into(), json!("caller"))]))
            } else {
                failure
            })
        });
    }
    let mut session = Agent::builder("a")
        .instructions("x")
        .model("p", "gpt-6-luna")
        .tool(call)
        .build()?
        .session()
        .model_provider("p", model)
        .interceptor(review)
        .open()?;
    session.run("check").await?;
    let after = results.lock().map_err(|_| "results")?;
    assert_eq!(Some(&json!(*after)), expected.get("after"), "{mode}");
    let seen = values.lock().map_err(|_| "values")?;
    if matches!(mode, "plain" | "timeout") {
        // The Rust future never produced a value, so only the failure needs metadata.
        assert_eq!(seen.as_slice(), &[Value::Null]);
    } else {
        assert_eq!(Some(&json!(*seen)), expected.get("values"), "{mode}");
    }
    Ok(())
}

#[tokio::test]
async fn wrapped_failures_and_timeouts_preserve_tool_metadata() -> Test {
    let cases: std::collections::BTreeMap<String, Value> = serde_json::from_str(include_str!("tool_notices.json"))?;
    for mode in ["timeout", "plain", "skip", "replace", "preset"] {
        let scenario = provenance(mode, cases.get(mode).ok_or("scenario")?);
        tokio::time::timeout(std::time::Duration::from_secs(5), scenario).await??;
    }
    Ok(())
}

async fn finish_second_first(ready: Arc<tokio::sync::Notify>, args: Value) -> Result<u64, ai_agent_sdk::Error> {
    let n = args.get("n").and_then(Value::as_u64).unwrap_or_default();
    if n == 1 {
        ready.notified().await;
    } else {
        ready.notify_one();
    }
    Ok(n + 10)
}

#[tokio::test]
async fn overlapping_bodies_keep_their_own_arguments_and_metadata() -> Test {
    let cases: Value = serde_json::from_str(include_str!("tool_notices.json"))?;
    let ready = Arc::new(tokio::sync::Notify::new());
    let parallel = tool("t", "t", json!({"type":"object"}), move |args: Value, _| {
        finish_second_first(ready.clone(), args)
    })
    .is_concurrency_safe(|_| true)
    .meta(|value, args| {
        Some(serde_json::Map::from_iter([
            ("value".into(), json!(value)),
            ("args".into(), args.clone()),
        ]))
    });
    let results = Arc::new(Mutex::new(Vec::new()));
    let after = results.clone();
    let review = ToolInterceptor::default().after(move |answer| {
        after
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(json!(answer.result.meta()));
        std::future::ready(PostToolDecision::Accept)
    });
    let mut session = Agent::builder("a")
        .instructions("x")
        .model("p", "gpt-6-luna")
        .tool(parallel)
        .build()?
        .session()
        .interceptor(review)
        .model_provider("p", |request: ModelRequest| {
            let done = request
                .messages
                .iter()
                .flat_map(|m| &m.content)
                .any(|b| b.kind == "tool-result");
            let chunks = if done {
                vec![Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)]
            } else {
                vec![
                    Chunk::tool_call(0, "a", "t", json!({"n":1})),
                    Chunk::tool_call(1, "b", "t", json!({"n":2})),
                    Chunk::Finish(Finish::ToolCalls),
                ]
            };
            futures_util::stream::iter(chunks.into_iter().map(Ok))
        })
        .open()?;
    tokio::time::timeout(std::time::Duration::from_secs(5), session.run("check")).await??;
    let after = results.lock().map_err(|_| "results")?;
    assert_eq!(Some(&json!(*after)), cases.get("together"));
    Ok(())
}
