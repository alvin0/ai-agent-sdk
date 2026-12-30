//! Callback order and outcomes recorded via the public API of 0.1.19.
use ai_agent_sdk::{
    Agent, ApprovalAnswer, Chunk, Error, Finish, ModelRequest, PermissionDecision, PostToolDecision, ToolDecision,
    ToolInterceptor, ToolReview, tool,
};
use futures_util::stream;
use serde_json::{Map, Value, json};
use std::sync::{Arc, Mutex};

type Log = Arc<Mutex<Vec<Value>>>;
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn record(log: &Log, item: Value) {
    if let Ok(mut rows) = log.lock() {
        rows.push(item);
    }
}

fn review(kind: &str, input: ToolReview, log: &Log) -> ToolDecision {
    record(log, json!(["before", input.args]));
    match kind {
        "allow" => ToolDecision::Allow,
        "denied" => ToolDecision::Deny("gate".to_owned()),
        "missing" => ToolDecision::RequestApproval,
        "reject" if input.args == json!({"n":2}) => ToolDecision::Deny("revised".to_owned()),
        _ => ToolDecision::Ask("sensitive".to_owned()),
    }
}

fn decision(kind: &str) -> PermissionDecision {
    match kind {
        "veto" => PermissionDecision::Deny(None),
        "hook" => PermissionDecision::DenyByHook(None),
        "abort" => PermissionDecision::Abort(None),
        "abort-reason" => PermissionDecision::Abort(Some("withdrawn".to_owned())),
        "retain" | "broker" | "broker-denial" | "missing" => PermissionDecision::Abstain,
        "revoke" => PermissionDecision::Revise(json!({"n":2})),
        "invalid" => PermissionDecision::Approve(json!("broken")),
        _ => PermissionDecision::Approve(json!({"n":2})),
    }
}

fn classifier(kind: &str, policy: ToolInterceptor, log: Option<Log>) -> ToolInterceptor {
    if kind != "classify" {
        return policy;
    }
    policy.rewrites_arguments(move |_| {
        if let Some(log) = &log {
            record(log, json!("rewrites"));
        }
        false
    })
}

fn initial(kind: &'static str, log: &Log) -> ToolInterceptor {
    let before = log.clone();
    let permission = log.clone();
    let notice = log.clone();
    ToolInterceptor::default()
        .before(move |call| std::future::ready(review(kind, call, &before)))
        .permission(move |input| {
            record(&permission, json!(["first", input.call.args, input.reason]));
            std::future::ready(match kind {
                "missing" | "broker" | "broker-denial" => PermissionDecision::Abstain,
                _ => PermissionDecision::Allow,
            })
        })
        .denied(move |input| {
            record(&notice, json!(["notice", input.call.args, input.reason, input.by]));
            std::future::ready(())
        })
}

fn revision(kind: &'static str, log: &Log) -> ToolInterceptor {
    let permission = log.clone();
    let notice = log.clone();
    ToolInterceptor::default()
        .permission(move |input| {
            record(&permission, json!(["second", input.call.args, input.reason]));
            std::future::ready(decision(kind))
        })
        .denied(move |input| {
            record(
                &notice,
                json!(["second-notice", input.call.args, input.reason, input.by]),
            );
            std::future::ready(())
        })
}

fn last(kind: &'static str, log: &Log) -> ToolInterceptor {
    let permission = log.clone();
    let after = log.clone();
    ToolInterceptor::default()
        .permission(move |input| {
            record(&permission, json!(["last", input.call.args, input.reason]));
            std::future::ready(if kind == "late-veto" {
                PermissionDecision::Deny(Some("conflict".to_owned()))
            } else {
                PermissionDecision::Abstain
            })
        })
        .after(move |ctx| {
            record(&after, json!(["after", ctx.call.args]));
            std::future::ready(PostToolDecision::Accept)
        })
}

fn respond(request: ModelRequest) -> Vec<Chunk> {
    let has_result = request
        .messages
        .iter()
        .flat_map(|m| m.content.iter())
        .any(|b| b.kind == "tool-result");
    if has_result {
        vec![
            Chunk::text_end(0, "ok"),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::Stop),
        ]
    } else {
        vec![
            Chunk::tool_call(0, "c", "deliver", json!({"n":1})),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::ToolCalls),
        ]
    }
}

async fn scenario(kind: &'static str) -> Test<Value> {
    let log = Log::default();
    let body = log.clone();
    let broker = log.clone();
    let classify = log.clone();
    let function = tool(
        "deliver",
        "Send",
        json!({"type":"object"}),
        move |args: Map<String, Value>, _| {
            record(&body, json!(["body", args]));
            async { Ok("ok") }
        },
    )
    .is_concurrency_safe(move |_| {
        record(&classify, json!("concurrent"));
        true
    });
    let mut builder = Agent::builder("a")
        .model("p", "test")
        .instructions("x")
        .tool(function)
        .build()?
        .session()
        .interceptor(classifier(kind, initial(kind, &log), Some(log.clone())))
        .interceptor(classifier(kind, revision(kind, &log), None))
        .interceptor(classifier(kind, last(kind, &log), None))
        .model_provider("p", move |request| stream::iter(respond(request).into_iter().map(Ok)));
    if kind != "missing" {
        builder = builder.approve(move |input| {
            record(&broker, json!(["broker", input.call.args, input.reason]));
            std::future::ready(if kind == "broker-denial" {
                ApprovalAnswer::Decline
            } else {
                ApprovalAnswer::Allow
            })
        });
    }
    let mut session = builder.open()?;
    let reply = session.run("hi").await;
    let rows = log.lock().map_err(|_| "log")?;
    Ok(match reply {
        Err(Error::Tool { code, message }) => json!({"kind":kind,"log":*rows,"error":{"code":code,"message":message}}),
        Ok(reply) => json!({"kind":kind,"log":*rows,"result":reply.text}),
        Err(error) => return Err(error.into()),
    })
}

#[tokio::test]
async fn grants_are_scoped_to_the_reviewed_arguments_and_later_policies_can_veto() -> Test {
    let evidence: Value = serde_json::from_str(include_str!("permission_chain.json"))?;
    let cases = evidence.get("sessions").and_then(Value::as_array).ok_or("sessions")?;
    for kind in [
        "allow",
        "denied",
        "missing",
        "broker",
        "broker-denial",
        "veto",
        "hook",
        "abort",
        "abort-reason",
        "retain",
        "revoke",
        "replace",
        "reject",
        "late-veto",
        "invalid",
        "classify",
    ] {
        let row = cases
            .iter()
            .find(|r| r.get("kind") == Some(&json!(kind)))
            .ok_or("case")?;
        assert_eq!(&scenario(kind).await?, row, "{kind}");
    }
    Ok(())
}
