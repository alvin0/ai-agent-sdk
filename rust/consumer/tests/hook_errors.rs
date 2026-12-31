//! Hook transport failures and interceptor timing compared with 0.1.19.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, Hook, HookData, HookEvent, HookInput, HookOutput, HttpHook, ModelRequest,
    PostToolDecision, ToolInterceptor, model_stream, tool,
};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[tokio::test]
async fn only_a_hook_handler_error_crosses_the_http_boundary() -> Test {
    let expected: Value = serde_json::from_str(include_str!("hook_errors.json"))?;
    let mut failures = Vec::new();
    for error in [Error::host("internal details"), Error::hook_handler("explicit failure")] {
        let custom = error.clone();
        let hook = HttpHook::new("http://127.0.0.1:1/hooks")?.fetch(move |_| std::future::ready(Err(custom.clone())));
        let rejected = hook
            .run(HookInput::session_start("startup"))
            .await
            .err()
            .ok_or("unexpected success")?;
        let Error::HookHandler { message } = &rejected else {
            return Err(rejected.into());
        };
        failures.push(json!([rejected == error, message]));
    }
    assert_eq!(expected.get("failures"), Some(&json!(failures)));
    Ok(())
}

#[tokio::test]
async fn body_time_excludes_the_slow_result_interceptor() -> Test {
    let expected: Value = serde_json::from_str(include_str!("hook_errors.json"))?;
    let trace = Arc::new(Mutex::new(Vec::new()));
    let first = AtomicBool::new(true);
    let layer = trace.clone();
    let event = trace.clone();
    let (send, mut receive) = tokio::sync::mpsc::unbounded_channel();
    let mut session = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .tool(tool("t", "run", json!({"type":"object"}), |_: Value, _| async {
            Ok("ok".to_owned())
        }))
        .build()?
        .session()
        .model_provider("p", move |_: ModelRequest| {
            if first.swap(false, Ordering::Relaxed) {
                model_stream([
                    Chunk::tool_call(0, "a", "t", json!({})),
                    Chunk::Finish(Finish::ToolCalls),
                ])
            } else {
                model_stream([Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)])
            }
        })
        .interceptor(ToolInterceptor::default().after(move |_| {
            let layer = layer.clone();
            async move {
                tokio::time::sleep(Duration::from_millis(300)).await;
                layer.lock().unwrap_or_else(|e| e.into_inner()).push("after");
                PostToolDecision::Accept
            }
        }))
        .lifecycle_hook(Hook::new(HookEvent::PostToolUse), move |input| {
            event.lock().unwrap_or_else(|e| e.into_inner()).push("hook");
            if let HookData::PostToolUse {
                duration_ms: Some(ms), ..
            } = input.data()
            {
                let _ = send.send(json!(ms.as_secs_f64() * 1000.0));
            }
            std::future::ready(Ok(HookOutput::default()))
        })
        .open()?;
    session.run("hi").await?;
    let duration = receive.try_recv()?.as_f64().ok_or("duration")?;
    assert_eq!(expected.get("trace"), Some(&json!(*trace.lock().map_err(|_| "trace")?)));
    assert_eq!(
        expected.get("durations"),
        Some(&json!([(0.0..100.0).contains(&duration)])),
        "measured {duration}ms"
    );
    Ok(())
}
