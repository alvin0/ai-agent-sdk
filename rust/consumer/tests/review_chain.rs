//! Continuations and post-tool decisions use the common tool scheduler.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, ModelRequest, NextDecision, PostToolDecision, PostToolReview, ToolDecision,
    ToolInterceptor, ToolReview, tool,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Log = Arc<Mutex<Vec<Value>>>;
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn record(log: &Log, item: Value) {
    if let Ok(mut rows) = log.lock() {
        rows.push(item);
    }
}

fn before(name: &str, kind: &str, input: ToolReview, log: &Log) -> ToolDecision {
    record(log, json!([name, input.args]));
    match (name, kind) {
        ("first", "short") => ToolDecision::Allow,
        ("first", "rewrite") => ToolDecision::ContinueWith(json!({"n":2})),
        ("second", "deny" | "overrule") => ToolDecision::Deny("private".into()),
        _ => ToolDecision::Continue,
    }
}

fn after(name: &str, kind: &str, review: PostToolReview, log: &Log) -> PostToolDecision {
    record(
        log,
        json!([
            name,
            review.call.args,
            review.result.is_error(),
            review.result.content()
        ]),
    );
    match (name, kind) {
        ("filter", "replace" | "replace-failed" | "replace-again") => PostToolDecision::replace("filtered"),
        ("filter", "block") => PostToolDecision::block("quiet", "SHH"),
        _ => PostToolDecision::Continue,
    }
}

async fn reconsider(log: Log, kind: &str, next: NextDecision<ToolDecision>) -> ToolDecision {
    let Ok(inner) = next.run().await else {
        return ToolDecision::Deny("stopped".into());
    };
    match (kind, inner) {
        ("overrule", ToolDecision::Deny(reason)) => {
            record(&log, json!(["outer",{"kind":"deny","reason":reason}]));
            ToolDecision::Allow
        }
        ("veto", ToolDecision::Allow) => ToolDecision::Deny("outer veto".into()),
        (_, answer) => answer,
    }
}

async fn rewrite(log: Log, kind: &str, next: NextDecision<PostToolDecision>) -> PostToolDecision {
    let Ok(inner) = next.run().await else {
        return PostToolDecision::Accept;
    };
    if kind == "replace-again"
        && let PostToolDecision::Replace(content) = inner
    {
        record(&log, json!(["outer after",{"kind":"replace","content":content}]));
        return PostToolDecision::replace("final");
    }
    inner
}

fn policy(names: (&'static str, &'static str), kind: &'static str, log: &Log) -> ToolInterceptor {
    let first = log.clone();
    let second = log.clone();
    if names.0 == "first" && matches!(kind, "overrule" | "replace-again" | "veto") {
        return ToolInterceptor::new()
            .before_with_next(move |input, next| {
                record(&first, json!(["first", input.args]));
                reconsider(first.clone(), kind, next)
            })
            .after_with_next(move |input, next| {
                record(
                    &second,
                    json!([
                        "check",
                        input.call.args,
                        input.result.is_error(),
                        input.result.content()
                    ]),
                );
                rewrite(second.clone(), kind, next)
            });
    }
    ToolInterceptor::new()
        .before(move |input| std::future::ready(before(names.0, kind, input, &first)))
        .after(move |input| std::future::ready(after(names.1, kind, input, &second)))
}

fn respond(request: ModelRequest, log: &Log) -> Vec<Chunk> {
    let rows = request
        .messages
        .iter()
        .flat_map(|message| message.content.iter())
        .filter(|block| block.kind == "tool-result");
    let mut initial = true;
    for result in rows {
        initial = false;
        record(log, json!(result));
    }
    if initial {
        vec![
            Chunk::tool_call(0, "c", "t", json!({"n":1})),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::ToolCalls),
        ]
    } else {
        vec![
            Chunk::text_end(0, "ok"),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::Stop),
        ]
    }
}

async fn scenario(kind: &'static str) -> Test<Value> {
    let log = Log::default();
    let results = Log::default();
    let seen = results.clone();
    let body = log.clone();
    let function = tool("t", "t", json!({"type":"object"}), move |_: Value, _| {
        let log = body.clone();
        async move {
            record(&log, json!(["body"]));
            if matches!(kind, "failed" | "replace-failed") {
                return Err(Error::tool("bad"));
            }
            Ok(7)
        }
    });
    let mut session = Agent::builder("a")
        .model("p", "test")
        .instructions("x")
        .tool(function)
        .build()?
        .session()
        .interceptor(policy(("first", "check"), kind, &log))
        .interceptor(policy(("second", "filter"), kind, &log))
        .model_provider("p", move |request: ModelRequest| {
            stream::iter(respond(request, &seen).into_iter().map(Ok))
        })
        .open()?;
    let reply = session.run("hi").await?;
    Ok(json!({"kind":kind,"log":*log.lock().map_err(|_|"log")?,
        "results":*results.lock().map_err(|_|"results")?,"text":reply.text}))
}

#[tokio::test]
async fn interceptor_chains_review_original_results_and_commit_replacements() -> Test {
    let expected: Vec<Value> = serde_json::from_str(include_str!("review_chain.json"))?;
    for kind in [
        "veto",
        "overrule",
        "replace-again",
        "pass",
        "short",
        "deny",
        "rewrite",
        "replace",
        "block",
        "failed",
        "replace-failed",
    ] {
        let row = expected
            .iter()
            .find(|r| r.get("kind") == Some(&json!(kind)))
            .ok_or("case")?;
        assert_eq!(&scenario(kind).await?, row, "{kind}");
    }
    Ok(())
}
