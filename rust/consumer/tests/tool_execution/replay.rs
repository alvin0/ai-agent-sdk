use super::{Chunk, Error, Finish, ModelRequest, Service, Test, ToolExecution, Value, json};
fn layer(service: &Service, name: &'static str) -> ai_agent_sdk::ToolInterceptor {
    let log = service.clone();
    ai_agent_sdk::ToolInterceptor::new().around(move |_, next| {
        let log = log.clone();
        async move {
            log.record(json!(format!("open {name}")));
            let reply = next.await?;
            let value = reply.value().ok_or_else(|| Error::host("missing result"))?;
            log.record(json!(format!("close {name} {value}")));
            Ok(reply)
        }
    })
}

pub(super) async fn replay() -> Test {
    use ai_agent_sdk::{Agent, PostToolDecision, ToolInterceptor, model_stream, tool};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let log = Service::new("replay");
    let store = Service::new("store");
    let adapter = ToolExecution::new(json!({"user":2}), |_| "id".into())?.store(store.clone());
    let body = log.clone();
    let review = log.clone();
    let function = tool("deliver", "send", json!({"type":"object"}), move |_: Value, _| {
        body.record(json!("body"));
        async { Ok(7) }
    });
    let round = AtomicUsize::new(0);
    let mut session = Agent::builder("client")
        .model("example", "offline")
        .tool(function)
        .build()?
        .session()
        .interceptor(layer(&log, "outer"))
        .interceptor(ToolInterceptor::execution(adapter))
        .interceptor(layer(&log, "inner"))
        .interceptor(ToolInterceptor::new().after(move |_| {
            review.record(json!("review"));
            async { PostToolDecision::replace("public") }
        }))
        .model_provider("example", move |_: ModelRequest| {
            let step = round.fetch_add(1, Ordering::Relaxed);
            let (chunk, finish) = if step.is_multiple_of(2) {
                (
                    Chunk::tool_call(0, format!("send-{step}"), "deliver", json!({})),
                    Finish::ToolCalls,
                )
            } else {
                (Chunk::text_end(0, "ok"), Finish::Stop)
            };
            model_stream([chunk, Chunk::usage(5, 2), Chunk::Finish(finish)])
        })
        .open()?;
    session.run("first").await?;
    session.run("again").await?;
    let recorded: Value = serde_json::from_str(include_str!("../tool_execution.json"))?;
    let events = log.events.lock().map_err(|_| "events")?;
    let operations = store.events.lock().map_err(|_| "operations")?;
    let actual = json!({"events":*events,"operations":*operations});
    assert_eq!(recorded.get("replay"), Some(&actual));
    Ok(())
}

pub(super) async fn rich() -> Test {
    use ai_agent_sdk::{Cancel, ToolContext, ToolResult, ToolReview};
    let execution = ToolExecution::new(json!({}), |_| "op".into())?;
    let context = ToolContext::new("a", 1, 1, Cancel::new());
    let input = ToolReview {
        tool_name: "deliver".into(),
        args: json!({}),
        context,
    };
    let success = ToolResult::success(json!({"rows":2}))?.conclude_turn()?;
    let failure = ToolResult::failed("DECLINED", "not ready")?;
    assert!(failure.clone().conclude_turn().is_err());
    let mut results = Vec::new();
    for result in [success, failure] {
        let visible = ToolResult::text("visible")?;
        let extra = ToolResult::text("extra")?;
        let value = result
            .with_content(visible.content().to_vec())
            .with_meta([("page".into(), json!(3))].into_iter().collect())
            .with_additional_context(extra.content().to_vec());
        let returned = execution.execute(input.clone(), async move { Ok(value) }).await?;
        assert_eq!(returned.concludes_turn(), !returned.is_error());
        assert_eq!(returned.additional_context().len(), 1);
        assert_eq!(returned.meta().and_then(|m| m.get("page")), Some(&json!(3)));
        results.push(returned);
    }
    let recorded: Value = serde_json::from_str(include_str!("../tool_execution.json"))?;
    assert_eq!(recorded.get("rich"), Some(&json!(results)));
    Ok(())
}
