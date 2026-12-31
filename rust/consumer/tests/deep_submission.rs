//! Replay submitted answers and sequential program calls from TypeScript 0.1.19.
use ai_agent_sdk::{
    ActionFusion, ActionFusionStep, Agent, AgentBuilder, AgentMode, Chunk, Content, EndReason, Error, Finish, Limits,
    ModelRequest, ReasoningBlock, ReasoningKind, UNCHANGED_ANSWER_MARKER, tool,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Log = Arc<Mutex<Vec<Value>>>;

fn record(log: &Log, value: Value) {
    if let Ok(mut entries) = log.lock() {
        entries.push(value)
    }
}
fn results(request: ModelRequest) -> Vec<Value> {
    request
        .messages
        .iter()
        .flat_map(|m| m.blocks())
        .filter_map(|part| {
            let Content::ToolResult { id, blocks, .. } = part else {
                return None;
            };
            let text = blocks
                .iter()
                .filter_map(|b| b.fields.get("text")?.as_str())
                .collect::<String>();
            Some(json!([id, text]))
        })
        .collect()
}

fn answer(text: impl Into<String>) -> Vec<Chunk> {
    vec![Chunk::text_end(0, text), Chunk::Finish(Finish::Stop)]
}

fn last(mode: &str) -> Vec<Chunk> {
    let marker = UNCHANGED_ANSWER_MARKER;
    match mode {
        "partial" => vec![
            Chunk::text_end(0, marker.chars().take(10).collect::<String>()),
            Chunk::Finish(Finish::MaxTokens),
        ],
        "reason" => vec![
            Chunk::ReasoningEnd {
                index: 0,
                block: ReasoningBlock::new("ok", ReasoningKind::Content),
            },
            Chunk::text_end(1, marker),
            Chunk::Finish(Finish::Stop),
        ],
        "literal" => answer(format!("{marker} text")),
        "suffix" => answer(format!("new\n{marker}")),
        _ => answer(marker),
    }
}

fn deep(mode: &str, n: usize) -> Vec<Chunk> {
    match n {
        0 => answer("draft"),
        1 | 3 => {
            let id = if n == 1 { "submit" } else { "again" };
            let mut calls = vec![Chunk::tool_call(
                0,
                id,
                "submit_result",
                json!({"summary":"checked","evidence":["notes"]}),
            )];
            if n == 1 && matches!(mode, "exempt" | "changed") {
                calls.push(Chunk::tool_call(1, "p", "progress", json!({})))
            }
            calls.push(Chunk::Finish(Finish::ToolCalls));
            calls
        }
        2 => last(mode),
        _ => answer("final"),
    }
}

fn submitter(mode: &str, log: Log) -> AgentBuilder {
    let progress = tool("progress", "Progress", json!({"type":"object"}), move |_: Value, _| {
        record(&log, json!("progress"));
        std::future::ready(Ok("reported"))
    })
    .completion_exempt(mode == "exempt");
    Agent::builder("deep").mode(AgentMode::Deep).tool(progress).max_steps(6)
}

fn child(name: &'static str, log: Log) -> ai_agent_sdk::FunctionTool {
    tool(name, name, json!({"type":"object"}), move |input: Value, _| {
        record(&log, json!([name, input]));
        std::future::ready(Ok(if name == "test" { 2 } else { 1 }))
    })
}

fn fusion(mode: String, log: &Log) -> Test<AgentBuilder> {
    let first = ActionFusionStep::new("edit", |_, _| Ok(json!({"label":"first"})));
    let maps = log.clone();
    let checks = log.clone();
    let bad = mode == "mapping";
    let budget = if mode == "budget" { 2 } else { 8 };
    let mounted = mode != "missing";
    let second = ActionFusionStep::new("test", move |_, prior| {
        record(&maps, json!(["mapping", prior]));
        if bad {
            return Err(Error::host("bad map"));
        }
        Ok(json!({"previous":prior.first()}))
    })
    .accept(move |value| {
        record(&checks, json!(["check", value]));
        if mode == "predicate" {
            return Err(Error::host("bad check"));
        }
        Ok(mode != "reject")
    });
    let fusion = ActionFusion::new("apply", "Edit and test", json!({"type":"object"}), [first, second])?;
    let builder = Agent::builder("basic")
        .mode(AgentMode::Basic)
        .tool(child("edit", log.clone()))
        .tool(child("test", log.clone()))
        .limits(Limits {
            tool_calls: Some(budget),
            ..Default::default()
        });
    Ok(if mounted {
        builder.program(fusion.grant())
    } else {
        builder.tool(fusion)
    })
}

fn action(n: usize) -> Vec<Chunk> {
    if n == 0 {
        vec![
            Chunk::tool_call(0, "x", "apply", json!({})),
            Chunk::Finish(Finish::ToolCalls),
        ]
    } else {
        answer("ok")
    }
}

async fn play(mode: String, kind: bool) -> Test<Value> {
    let actions = Log::default();
    let builder = if kind {
        submitter(&mode, actions.clone())
    } else {
        fusion(mode.clone(), &actions)?
    };
    let agent = builder.model("offline", "gpt-6-luna").compaction(None).build()?;
    let log = Log::default();
    let inputs = log.clone();
    let scenario = mode.clone();
    let steps = std::sync::atomic::AtomicUsize::new(0);
    let mut session = agent
        .session()
        .model_provider("offline", move |request: ModelRequest| {
            if let Ok(mut replies) = inputs.lock() {
                *replies = results(request)
            }
            let index = steps.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let next = if kind { deep(&scenario, index) } else { action(index) };
            stream::iter(next.into_iter().map(Ok))
        })
        .open()?;
    let reply = session.run("Check it").await?;
    if kind {
        let check = reply.completion().ok_or("no accepted submission")?;
        assert_eq!(check.summary, "checked");
        assert_eq!(check.evidence, ["notes"]);
    } else {
        assert!(reply.completion().is_none());
    }
    let key = if kind { "actions" } else { "log" };
    Ok(json!({"mode":mode,"text":reply.text,"complete":reply.completed(),
        "count":reply.tool_calls,"steps":reply.steps,"results":*log.lock().map_err(|_|"log")?,
        (key):*actions.lock().map_err(|_|"actions")?}))
}

#[tokio::test]
async fn restore_only_the_current_draft_and_run_authorized_fusion_steps() -> Test {
    let rows: Value = serde_json::from_str(include_str!("deep_submission.json"))?;
    for name in ["deep", "actions"] {
        let cases = rows.get(name).and_then(Value::as_array).ok_or("missing cases")?;
        assert_eq!(cases.len(), if name == "deep" { 7 } else { 6 });
        for row in cases {
            let mode = row.get("mode").and_then(Value::as_str).ok_or("mode")?;
            let actual = play(mode.to_owned(), name == "deep").await?;
            assert_eq!(&actual, row, "{mode}");
        }
    }
    Ok(())
}

fn fallback() -> Test<String> {
    let cases: Value = serde_json::from_str(include_str!("turn_hook_controls.json"))?;
    cases
        .as_array()
        .ok_or("turns")?
        .iter()
        .filter_map(|case| case.get("log")?.as_array())
        .flatten()
        .find_map(|row| {
            if row.get(0)? != "recover" || !row.get(3)?.as_array()?.is_empty() {
                return None;
            }
            row.get(2)?.as_str().map(str::to_owned)
        })
        .ok_or_else(|| "no recovery".into())
}

#[test]
fn recovery_is_provider_free_and_does_not_append_or_mark_the_task_complete() -> Test {
    use ai_agent_sdk::AGENT_CONTROL_TOOLS;
    assert_eq!(AGENT_CONTROL_TOOLS.complete, "submit_result");
    assert_eq!(AGENT_CONTROL_TOOLS.request_user_input, "request_user_input");
    let agent = Agent::builder("draft")
        .mode(AgentMode::Basic)
        .model("offline", "gpt-6-luna")
        .build()?;
    let session = agent
        .session()
        .model_provider("offline", |_: ModelRequest| stream::empty())
        .open()?;
    let context = session.terminal_recovery(&EndReason::Completed, UNCHANGED_ANSWER_MARKER);
    assert_eq!(context.text(), "");
    assert_eq!(context.default_text(), fallback()?);
    let first = session.create_terminal_recovery_message(context, None)?;
    let other = session.terminal_recovery(&EndReason::MaxTokens, "a");
    let second = session.create_terminal_recovery_message(other, Some("restored"))?;
    assert_ne!(first.extra.get("id"), second.extra.get("id"));
    assert_eq!(first.role, "assistant");
    assert_eq!(
        first.extra.get("source"),
        Some(&json!({"kind":"app","producer":"terminal-recovery"}))
    );
    assert_eq!(
        first.content.first().and_then(|b| b.fields.get("text")),
        Some(&json!(fallback()?))
    );
    assert_eq!(
        second.content.first().and_then(|b| b.fields.get("text")),
        Some(&json!("restored"))
    );
    assert!(session.history().is_empty());
    assert!(session.last_report().is_none());
    Ok(())
}
