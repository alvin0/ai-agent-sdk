//! A lifecycle registry and a tool interceptor share one admission and publication.
use ai_agent_sdk::{
    Agent, ApprovalAnswer, Chunk, ContentBlock, Error, Event, Finish, Hook, HookData, HookDecision, HookEvent,
    HookFailurePolicy, HookInput, HookOutput, ModelRequest, PostToolDecision, SessionBuilder, ToolDecision,
    ToolInterceptor, tool,
};
use serde_json::{Map, Value, json};
use std::sync::{Arc, Mutex};
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<Value>>>);

impl Log {
    fn push(&self, value: Value) {
        if let Ok(mut rows) = self.0.lock() {
            rows.push(value);
        }
    }
    fn rows(&self) -> Test<Vec<Value>> {
        Ok(self.0.lock().map_err(|_| "log")?.clone())
    }
}

fn identity(input: &HookInput) -> Value {
    json!([
        input.turn,
        input.step,
        input.conversation_id.is_some(),
        input.run_id.is_some()
    ])
}

fn before(kind: &str) -> Result<HookOutput, Error> {
    let answer = HookOutput::default();
    Ok(match kind {
        "deny" => answer.decide(HookDecision::Deny).with_reason("not allowed"),
        "throw" => return Err(Error::host("policy failed")),
        "stop" => answer.stop("halt here"),
        "invalid" => answer.updated_args(json!("wrong")),
        "ask" => answer.decide(HookDecision::Ask).with_reason("confirm"),
        _ => answer.updated_args(json!({"v":2})),
    })
}

fn permission(kind: &str) -> HookOutput {
    let answer = HookOutput::default();
    match kind {
        "reject" => answer.decide(HookDecision::Deny).with_reason("forbidden"),
        "revoke" => answer.decide(HookDecision::Abort).with_reason("withdrawn"),
        "broker" => answer,
        _ => answer.decide(HookDecision::Allow).updated_args(json!({"v":3})),
    }
}

fn admit(kind: &str, input: &HookInput, log: &Log) -> Result<HookOutput, Error> {
    let answer = HookOutput::default();
    Ok(match input.data() {
        HookData::PreToolUse { tool, raw_arguments } => {
            log.push(json!([
                "pre",
                tool.tool_name,
                tool.tool_call_id,
                raw_arguments,
                tool.args,
                identity(input)
            ]));
            return before(kind);
        }
        HookData::PermissionRequest { tool, reason } => {
            log.push(json!(["permission", tool.args, reason, identity(input)]));
            permission(kind)
        }
        HookData::PermissionDenied { tool, by, reason } => {
            log.push(json!(["denied", tool.args, by, reason]));
            answer.system_message("denied")
        }
        HookData::Notification {
            notification_type,
            message,
        } => {
            log.push(json!(["notice", notification_type, message]));
            answer
        }
        _ => return publish(kind, input, log),
    })
}

fn publish(kind: &str, input: &HookInput, log: &Log) -> Result<HookOutput, Error> {
    let answer = HookOutput::default();
    match input.data() {
        HookData::PostToolUse { tool, result, .. } => {
            log.push(json!(["post", tool.args, result.value(), identity(input)]));
            if kind == "block" {
                return Ok(answer.block("discard"));
            }
            return Ok(answer.updated_result([ContentBlock {
                kind: "text".into(),
                fields: [("text".into(), json!("redacted"))].into_iter().collect(),
            }]));
        }
        HookData::PostToolUseFailure {
            tool, result, error, ..
        } => {
            log.push(json!([
                "failure",
                tool.args,
                error.message,
                result.is_error(),
                identity(input)
            ]));
        }
        HookData::PostToolBatch { calls } => {
            let rows: Vec<_> = calls
                .iter()
                .map(|call| json!([call.tool_name, call.tool_call_id, call.is_error]))
                .collect();
            log.push(json!(["batch", rows, identity(input)]));
            if kind == "batch-block" {
                return Ok(answer.block("check again"));
            }
        }
        _ => return Err(Error::host("unexpected lifecycle event")),
    }
    Ok(answer)
}

fn subscribe(mut builder: SessionBuilder, kind: &'static str, log: &Log) -> SessionBuilder {
    let miss = log.clone();
    let peer = log.clone();
    let pre = Hook::new(HookEvent::PreToolUse);
    builder = builder.lifecycle_hook(pre.clone().matcher("absent"), move |_| {
        miss.push(json!("miss"));
        std::future::ready(Ok(HookOutput::default()))
    });
    for hook in [
        pre.clone().regex("^del").on_failure(HookFailurePolicy::Block),
        Hook::new(HookEvent::PermissionRequest),
        Hook::new(HookEvent::PermissionDenied),
        Hook::new(HookEvent::Notification),
        Hook::new(HookEvent::PostToolUse),
        Hook::new(HookEvent::PostToolUseFailure),
        Hook::new(HookEvent::PostToolBatch),
    ] {
        let log = log.clone();
        builder = builder.lifecycle_hook(hook, move |input| std::future::ready(admit(kind, &input, &log)));
    }
    builder.lifecycle_hook(pre.matcher("read|deliver"), move |input| {
        if let HookData::PreToolUse { tool, .. } = input.data() {
            peer.push(json!(["peer", tool.args]));
        }
        let answer = HookOutput::default();
        std::future::ready(Ok(match kind {
            "conflict" => answer.updated_args(json!({"v":4})),
            "same" => answer.updated_args(json!({"v":2})),
            _ => answer,
        }))
    })
}

fn policy(mut builder: SessionBuilder, kind: &str, log: &Log) -> SessionBuilder {
    if kind == "bare" {
        return builder;
    }
    let before = log.clone();
    let after = log.clone();
    let approval = log.clone();
    let batch = log.clone();
    if kind == "both" {
        builder = builder.after_tool_batch(move |_| {
            batch.push(json!("turn-batch"));
            std::future::ready(())
        });
    }
    builder
        .interceptor(
            ToolInterceptor::default()
                .before(move |input| {
                    before.push(json!(["before", input.args]));
                    std::future::ready(ToolDecision::Ask("verify".into()))
                })
                .after(move |input| {
                    after.push(json!(["after", input.call.args]));
                    std::future::ready(PostToolDecision::Accept)
                }),
        )
        .approve(move |input| {
            approval.push(json!(["approval", input.call.args, input.reason]));
            std::future::ready(ApprovalAnswer::Allow)
        })
}

fn reply(request: ModelRequest, log: &Log) -> Vec<Chunk> {
    let mut saw_tool = false;
    for block in request
        .messages
        .iter()
        .flat_map(|msg| msg.content.iter())
        .filter(|b| b.kind == "tool-result")
    {
        saw_tool = true;
        log.push(json!(block));
    }
    if saw_tool {
        vec![
            Chunk::text_start(0),
            Chunk::delta(0, "ok"),
            Chunk::text_end(0, "ok"),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::Stop),
        ]
    } else {
        vec![
            Chunk::raw_call(0, "c", "deliver", r#"{ "v": 1 }"#),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::ToolCalls),
        ]
    }
}

async fn scenario(kind: &'static str) -> Test<Value> {
    let log = Log::default();
    let body = log.clone();
    let classify = log.clone();
    let tools = Log::default();
    let results = tools.clone();
    let function = tool(
        "deliver",
        "Send",
        json!({"type":"object"}),
        move |args: Map<String, Value>, _| {
            body.push(json!(["execute", args]));
            async move {
                if kind == "failed" {
                    Err(Error::tool("offline"))
                } else {
                    Ok("sent")
                }
            }
        },
    )
    .is_concurrency_safe(move |_| {
        classify.push(json!("classify"));
        true
    });
    let builder = Agent::builder("a")
        .instructions("x")
        .model("p", "test")
        .tool(function)
        .build()?
        .session()
        .model_provider("p", move |req| {
            futures_util::stream::iter(reply(req, &results).into_iter().map(Ok))
        });
    let mut session = subscribe(policy(builder, kind, &log), kind, &log).open()?;
    let mut run = session.stream("hi");
    let mut messages = Vec::new();
    while let Some(event) = run.next().await {
        if let Ok(Event::HookSystemMessage(text)) = event {
            messages.push(text);
        }
    }
    let status = match run.finish().await {
        Ok(response) => json!(response.text),
        Err(Error::Tool { code, message } | Error::Hook { code, message } | Error::Model { code, message, .. }) => {
            json!([code, message])
        }
        Err(error) => return Err(error.into()),
    };
    Ok(json!({"kind":kind,"status":status,"log":log.rows()?,"tools":tools.rows()?,"messages":messages}))
}

#[tokio::test]
async fn lifecycle_hooks_review_and_publish_real_tool_calls() -> Test {
    let evidence: Vec<Value> = serde_json::from_str(include_str!("tool_hooks.json"))?;
    for kind in [
        "bare",
        "deny",
        "ask",
        "reject",
        "revoke",
        "broker",
        "invalid",
        "same",
        "conflict",
        "throw",
        "stop",
        "failed",
        "block",
        "batch-block",
        "both",
    ] {
        let expected = evidence
            .iter()
            .find(|row| row.get("kind") == Some(&json!(kind)))
            .ok_or("row")?;
        assert_eq!(&scenario(kind).await?, expected, "{kind}");
    }
    Ok(())
}
