//! A tool may base its safety on state changed by the preceding dispatch.
use ai_agent_sdk::{
    Agent, ApprovalAnswer, Cancel, Chunk, Error, Finish, Hook, HookEvent, HookOutput, ModelRequest, PreparedTool, Tool,
    ToolContext, ToolDecision, ToolInterceptor, ToolMode, ToolSchema,
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;
use tokio::sync::Notify;

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[derive(Default)]
struct Calls {
    cancel: Option<Cancel>,
    busy: AtomicBool,
    overlap: AtomicBool,
    next: Notify,
    log: Mutex<Vec<String>>,
}
impl Calls {
    fn note(&self, event: String) {
        self.log.lock().unwrap_or_else(|e| e.into_inner()).push(event);
    }
    async fn execute(&self, id: u64) -> Result<Value, Error> {
        self.note(format!("start{id}"));
        if id == 1 {
            if let Some(signal) = &self.cancel {
                signal.cancel("body one");
                return Ok(json!(id));
            }
            self.busy.store(true, Ordering::SeqCst);
            let _ = tokio::time::timeout(Duration::from_millis(250), self.next.notified()).await;
            self.busy.store(false, Ordering::SeqCst);
        } else {
            self.overlap.store(self.busy.load(Ordering::SeqCst), Ordering::SeqCst);
            self.next.notify_one();
        }
        Ok(json!(id))
    }
}

struct Ordered(Arc<Calls>, bool);
impl Tool for Ordered {
    fn schema(&self) -> ToolSchema {
        ToolSchema {
            name: "ordered".into(),
            description: "Observe scheduling.".into(),
            parameters: json!({"type":"object"}),
            timeout: None,
        }
    }
    fn prepare(&self, args: Value, ctx: ToolContext) -> Result<PreparedTool, Error> {
        self.prepare_with_policy(args, ctx, &|| false)
    }
    fn prepare_with_policy(
        &self,
        args: Value,
        _: ToolContext,
        rewrites: &dyn Fn() -> bool,
    ) -> Result<PreparedTool, Error> {
        let id = args
            .get("id")
            .and_then(Value::as_u64)
            .ok_or_else(|| Error::tool("missing id"))?;
        let log = self.0.clone();
        log.note(format!("parse{id}"));
        let mut mode = ToolMode::Exclusive;
        if !rewrites() {
            log.note(format!("classify{id}"));
            if !self.1 || !log.busy.load(Ordering::SeqCst) {
                mode = ToolMode::Parallel;
            }
        }
        Ok(PreparedTool::new(mode, async move { log.execute(id).await }))
    }
}

fn model(request: ModelRequest) -> impl futures_util::Stream<Item = Result<Chunk, Error>> {
    let replied = request
        .messages
        .iter()
        .flat_map(|m| m.content.iter())
        .any(|b| b.kind == "tool-result");
    let answer = if replied {
        vec![
            Chunk::text_end(0, "ok"),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::Stop),
        ]
    } else {
        vec![
            Chunk::tool_call(0, "a", "ordered", json!({"id":1})),
            Chunk::tool_call(1, "b", "ordered", json!({"id":2})),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::ToolCalls),
        ]
    };
    futures_util::stream::iter(answer.into_iter().map(Ok))
}

async fn compare(kind: &str, expected: &Value) -> Test {
    let calls = Arc::new(Calls::default());
    let mut setup = Agent::builder("a")
        .instructions("x")
        .model("p", "gpt-6-luna")
        .tool(Ordered(calls.clone(), kind == "busy"))
        .build()?
        .session()
        .model_provider("p", model);
    let hook = match kind {
        "other" => Some(Hook::new(HookEvent::PreToolUse).regex("^other$")),
        "permission" => Some(Hook::new(HookEvent::PermissionRequest).regex("^other$")),
        "matching" => Some(Hook::new(HookEvent::PreToolUse).regex("^ordered$")),
        "background" => Some(Hook::new(HookEvent::PreToolUse).background(true)),
        _ => None,
    };
    if let Some(hook) = hook {
        setup = setup.lifecycle_hook(hook, |_| std::future::ready(Ok(HookOutput::default())));
    }
    if kind == "approve" {
        let log = calls.clone();
        setup = setup
            .interceptor(ToolInterceptor::default().before(|_| std::future::ready(ToolDecision::Ask("check".into()))))
            .approve(move |_| {
                log.note("approve".into());
                std::future::ready(ApprovalAnswer::Allow)
            });
    }
    let mut session = setup.open()?;
    let reply = session.run("hi").await?;
    assert_eq!(reply.text, "ok");
    let order = calls.log.lock().map_err(|_| "calls")?;
    assert_eq!(expected.get("log"), Some(&json!(*order)), "{kind}");
    assert_eq!(
        expected.get("overlap"),
        Some(&json!(calls.overlap.load(Ordering::SeqCst))),
        "{kind}"
    );
    Ok(())
}

#[tokio::test]
async fn classification_observes_earlier_dispatch() -> Test {
    let data: Value = serde_json::from_str(include_str!("tool_admission.json"))?;
    for kind in ["parallel", "busy", "approve"] {
        compare(kind, data.get(kind).ok_or("missing case")?).await?;
    }
    Ok(())
}
#[tokio::test]
async fn only_matching_foreground_rules_can_force_exclusion() -> Test {
    let data: Value = serde_json::from_str(include_str!("tool_admission.json"))?;
    for kind in ["background", "other", "permission", "matching"] {
        compare(kind, data.get(kind).ok_or("missing case")?).await?;
    }
    Ok(())
}

#[tokio::test]
async fn an_abort_during_dispatch_still_classifies_the_sibling() -> Test {
    let data: Value = serde_json::from_str(include_str!("tool_admission.json"))?;
    let cancel = Cancel::new();
    let calls = Arc::new(Calls {
        cancel: Some(cancel.clone()),
        ..Calls::default()
    });
    let mut session = Agent::builder("a")
        .instructions("x")
        .model("p", "gpt-6-luna")
        .tool(Ordered(calls.clone(), false))
        .build()?
        .session()
        .model_provider("p", model)
        .open()?;
    let outcome = session.run_with_cancel("hi", cancel).await;
    assert!(matches!(outcome, Err(Error::Cancelled { .. })));
    assert_eq!(session.run("another").await?.text, "ok");
    let order = calls.log.lock().map_err(|_| "calls")?;
    assert_eq!(data.pointer("/together/trace"), Some(&json!(*order)));
    Ok(())
}
