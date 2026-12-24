use ai_agent_sdk_core::run_engine::{AgentRun, Fault, HistoryEvent, Step};
use serde_json::{Value, json};

fn engine(parallel: u32) -> Result<AgentRun, Box<dyn std::error::Error>> {
    Ok(AgentRun::new(serde_json::from_value(json!({
        "provider": "offline",
        "model": "gpt-6-luna",
        "traceId": "trace",
        "turn": 1,
        "maxParallel": parallel,
        "tools": ["lookup"],
        "history": [],
    }))?)?)
}

fn model(
    step: &Step,
    chunks: &[Value],
) -> Result<Vec<ai_agent_sdk_core::run_engine::Completion>, Box<dyn std::error::Error>> {
    let effect = serde_json::to_value(step.effects.first().ok_or("expected effect")?)?;
    let id = effect.get("id").ok_or("expected effect id")?;
    Ok(serde_json::from_value(json!([
        {"kind": "model", "id": id, "chunks": chunks, "eof": true}
    ]))?)
}

fn result_call_id(event: &HistoryEvent) -> Option<Value> {
    if let HistoryEvent::ToolResult { call_id, .. } = event {
        Some(json!(call_id))
    } else {
        None
    }
}

#[test]
fn tool_slots_keep_model_order_across_waves() -> Result<(), Box<dyn std::error::Error>> {
    for parallel in 1..=5 {
        let mut engine = engine(parallel)?;
        let step = engine.start()?;
        let mut chunks: Vec<_> = (0..5)
            .map(|index| {
                json!({
                    "type": "block-end", "index": index, "block": {
                        "type": "tool-call", "id": format!("call-{index}"), "name": "lookup", "arguments": "{}"
                    }
                })
            })
            .collect();
        chunks.push(json!({"type": "finish", "reason": {"kind": "tool-calls"}}));
        let mut step = engine.resume(model(&step, &chunks)?)?;
        let mut order = Vec::new();
        while serde_json::to_value(step.effects.first().ok_or("expected effect")?)?
            .get("kind")
            .and_then(Value::as_str)
            == Some("execute")
        {
            assert!(step.effects.len() <= usize::try_from(parallel)?);
            let effects = serde_json::to_value(&step.effects)?;
            let replies = effects
                .as_array()
                .ok_or("expected effect array")?
                .iter()
                .map(|effect| {
                    let id = effect.get("id");
                    let value = effect.get("call").and_then(|call| call.get("callId"));
                    json!({"kind": "tool", "id": id, "result": {"value": value}})
                })
                .collect::<Vec<_>>();
            step = engine.resume(serde_json::from_value(json!(replies))?)?;
            order.extend(step.history.iter().filter_map(result_call_id));
        }
        assert_eq!(
            order,
            (0..5).map(|index| json!(format!("call-{index}"))).collect::<Vec<_>>()
        );
        let done = engine.resume(model(&step, &[json!({"type": "finish", "reason": {"kind": "stop"}})])?)?;
        assert_eq!(serde_json::to_value(done.done)?.get("toolCalls"), Some(&json!(5)));
    }
    Ok(())
}

#[test]
fn rejected_completion_batch_does_not_consume_pending_work() -> Result<(), Box<dyn std::error::Error>> {
    let mut engine = engine(2)?;
    let step = engine.start()?;
    assert!(matches!(engine.resume(vec![]), Err(Fault::CompletionCount)));
    let wrong = serde_json::from_value(json!([{"kind": "model", "id": 22, "chunks": [], "eof": true}]))?;
    assert!(matches!(engine.resume(wrong), Err(Fault::CompletionOrder)));
    let wrong = serde_json::from_value(json!([{"kind": "tool", "id": 0, "result": {}}]))?;
    assert!(matches!(engine.resume(wrong), Err(Fault::CompletionKind)));
    let done = engine.resume(model(&step, &[json!({"type": "finish", "reason": {"kind": "stop"}})])?)?;
    assert!(done.done.is_some());
    assert!(matches!(engine.resume(vec![]), Err(Fault::Finished)));
    Ok(())
}

#[test]
fn disconnected_host_failure_and_abort_are_terminal() -> Result<(), Box<dyn std::error::Error>> {
    let mut run = engine(1)?;
    let step = run.start()?;
    assert!(step.done.is_none());
    let failure = serde_json::from_value(json!([{"kind": "failure", "id": 0, "error": 41}]))?;
    let done = run.resume(failure)?;
    assert_eq!(
        serde_json::to_value(done.done)?.get("reason"),
        Some(&json!({"kind": "host-failure", "error": 41}))
    );
    assert!(matches!(run.abort(), Err(Fault::Finished)));
    let done = engine(1)?.abort()?;
    assert_eq!(
        serde_json::to_value(done.done)?.get("reason"),
        Some(&json!({"kind": "aborted"}))
    );
    Ok(())
}

#[test]
fn session_keeps_committed_history_across_runs() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = ai_agent_sdk_core::run_engine::JsonSession::new(
        r#"{"provider":"offline","model":"gpt-6-luna","maxParallel":1,"tools":[]}"#,
    )?;
    let stamp = json!({"at":"2026-12-10T00:00:00.000Z","monotonicMs":1});
    for turn in 1..=3 {
        let args = json!({
            "input": format!("input-{turn}"), "runId": format!("run-{turn}"),
            "traceId": format!("trace-{turn}"), "stamp": stamp,
        });
        let publication: Value = serde_json::from_str(&session.start(&args.to_string())?)?;
        let effect = publication.pointer("/step/effects/0").ok_or("expected model effect")?;
        let messages = effect
            .get("messages")
            .and_then(Value::as_array)
            .ok_or("missing messages")?;
        assert_eq!(messages.len(), turn * 2 - 1);
        assert!(session.start(&args.to_string()).is_err());
        let args = json!({
            "stamp": stamp, "replies": [{
                "kind": "model", "id": effect.get("id"), "eof": true,
                "chunks": [
                    {"type": "block-end", "index": 0, "block": {"type": "text", "text": "done"}},
                    {"type": "finish", "reason": {"kind": "stop"}}
                ],
            }],
        });
        let result: Value = serde_json::from_str(&session.resume(&args.to_string())?)?;
        assert_eq!(result.pointer("/response/text"), Some(&json!("done")));
        assert_eq!(result.pointer("/response/outcome/steps"), Some(&json!(1)));
    }
    let snapshot: Value = serde_json::from_str(&session.snapshot()?)?;
    assert_eq!(snapshot.get("entries").and_then(Value::as_array).map(Vec::len), Some(6));
    Ok(())
}

#[test]
fn scheduler_commits_parallel_calls_before_starting_an_exclusive_call() -> Result<(), Box<dyn std::error::Error>> {
    let mut run = AgentRun::new(serde_json::from_value(json!({
        "provider": "offline", "model": "gpt-6-luna", "traceId": "trace", "turn": 1,
        "maxParallel": 8, "useToolScheduler": true, "tools": ["lookup"], "history": [],
    }))?)?;
    let first = run.start()?;
    let chunks = [
        json!({"type":"tool-call-delta","index":3,"id":"parallel","name":"lookup","argumentsDelta":"{}"}),
        json!({"type":"tool-call-delta","index":5,"id":"exclusive","name":"lookup","argumentsDelta":"{}"}),
        json!({"type":"finish","reason":{"kind":"tool-calls"}}),
    ];
    let mut step = run.resume(model(&first, &chunks)?)?;
    let transitions = [
        (
            "prepareTool",
            json!({"kind":"toolPrepared","preparation":{"kind":"ready","args":4,"mode":"parallel"}}),
        ),
        ("startTool", json!({"kind":"toolStarted"})),
        (
            "prepareTool",
            json!({"kind":"toolPrepared","preparation":{"kind":"ready","args":8,"mode":"exclusive"}}),
        ),
        (
            "settleTools",
            json!({
                "kind": "toolsSettled",
                "results": [{"slot": 0, "outcome": {"kind":"result", "result":{"value":"first"}}}]
            }),
        ),
        ("startTool", json!({"kind":"toolStarted"})),
        (
            "settleTools",
            json!({
                "kind": "toolsSettled",
                "results": [{"slot": 1, "outcome": {"kind":"result", "result":{"value":"second"}}}]
            }),
        ),
    ];
    for (expect, mut reply) in transitions {
        let effect = serde_json::to_value(step.effects.first().ok_or("expected effect")?)?;
        assert_eq!(effect.get("kind"), Some(&json!(expect)));
        let id = effect.get("id").ok_or("missing effect id")?;
        reply
            .as_object_mut()
            .ok_or("expected reply record")?
            .insert("id".into(), id.clone());
        step = run.resume(serde_json::from_value(json!([reply]))?)?;
        if expect == "settleTools" {
            assert!(matches!(step.history.first(), Some(HistoryEvent::ToolResult { .. })));
        }
    }
    let done = run.resume(model(&step, &[])?)?;
    assert_eq!(serde_json::to_value(done.done)?.get("toolCalls"), Some(&json!(2)));
    Ok(())
}

#[test]
fn before_step_uses_one_snapshot_and_rejects_before_opening_a_model_stream() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = ai_agent_sdk_core::run_engine::JsonSession::new(
        r#"{"provider":"offline","model":"gpt-6-luna","maxParallel":1,"tools":[],"hooks":{"beforeStep":true}}"#,
    )?;
    let stamp = json!({"at":"2026-12-10T00:00:00.000Z","monotonicMs":1});
    let input = json!({"input":"draft","runId":"run","traceId":"trace","stamp":stamp});
    let started: Value = serde_json::from_str(&session.start(&input.to_string())?)?;
    let hook = started.pointer("/step/effects/0").ok_or("missing hook effect")?;
    assert_eq!(hook.get("kind"), Some(&json!("beforeStep")));
    assert_eq!(
        started.pointer("/snapshot/entries/0/event/message/content/0/text"),
        Some(&json!("draft"))
    );
    let reply = json!({
        "stamp": stamp, "replies": [{
            "id": hook.get("id"), "kind": "stepDecision",
            "decision": {"kind":"reject","reason":"blocked by the application"}
        }]
    });
    let result: Value = serde_json::from_str(&session.resume(&reply.to_string())?)?;
    assert_eq!(result.pointer("/step/effects"), Some(&json!([])));
    assert_eq!(
        result.pointer("/response/outcome/reason"),
        Some(&json!({"kind":"error", "failure":{"code":"STEP_REJECTED", "message":"blocked by the application"}}))
    );
    Ok(())
}

#[test]
fn checkpoint_receipt_reuses_the_model_request_without_reserializing_history() -> Result<(), Box<dyn std::error::Error>>
{
    let mut run = AgentRun::new(serde_json::from_value(json!({
        "provider": "offline", "model": "gpt-6-luna", "traceId": "trace", "turn": 1,
        "maxParallel": 1, "tools": [], "history": [], "hooks": {"checkpoint": true}
    }))?)?;
    let started = run.start()?;
    let checkpoint = serde_json::to_value(started.effects.first().ok_or("missing checkpoint effect")?)?;
    assert_eq!(checkpoint.get("kind"), Some(&json!("checkpointModel")));
    assert!(checkpoint.get("messages").is_some());
    assert!(
        !started
            .events
            .iter()
            .any(|event| matches!(event, ai_agent_sdk_core::run_engine::Event::StepStart { .. }))
    );

    let wrong =
        serde_json::from_value(json!([{"kind": "model", "id": checkpoint.get("id"), "chunks": [], "eof": true}]))?;
    assert!(matches!(run.resume(wrong), Err(Fault::CompletionKind)));

    let passed = serde_json::from_value(json!([{"kind": "checkpointModel", "id": checkpoint.get("id")}]))?;
    let dispatched = run.resume(passed)?;
    let effect = serde_json::to_value(dispatched.effects.first().ok_or("missing model dispatch")?)?;
    assert_eq!(effect.get("kind"), Some(&json!("dispatchModel")));
    assert_eq!(effect.get("request"), checkpoint.get("id"));
    assert!(effect.get("messages").is_none());
    assert!(
        dispatched
            .events
            .iter()
            .any(|event| matches!(event, ai_agent_sdk_core::run_engine::Event::StepStart { .. }))
    );

    let done = run.resume(model(
        &dispatched,
        &[json!({"type": "finish", "reason": {"kind": "stop"}})],
    )?)?;
    assert!(done.done.is_some());
    Ok(())
}

#[test]
fn session_abort_decodes_fractional_clock_samples() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = ai_agent_sdk_core::run_engine::JsonSession::new(
        r#"{"provider":"offline","model":"gpt-6-luna","maxParallel":1,"tools":[]}"#,
    )?;
    let started = json!({
        "input": "Produce a partial report.", "runId": "run", "traceId": "trace",
        "stamp": {"at":"2026-12-10T00:00:00.000Z", "monotonicMs": 1.25}
    });
    let _ = session.start(&started.to_string())?;
    let abort = json!({
        "stamp": {"at":"2026-12-10T00:00:00.000Z", "monotonicMs": 2.75},
        "modelTiming": {
            "modelCallId": "model-call", "spanId": "span", "firstOutputMs": 0.5,
            "started": {"at":"2026-12-10T00:00:00.000Z", "monotonicMs": 1.5},
            "ended": {"at":"2026-12-10T00:00:00.000Z", "monotonicMs": 2.75}
        }
    });
    let result: Value = serde_json::from_str(&session.abort(&abort.to_string())?)?;
    assert_eq!(result.pointer("/response/outcome/reason/kind"), Some(&json!("aborted")));
    assert_eq!(
        result.pointer("/response/report/modelCalls/0/firstOutputMs"),
        Some(&json!(0.5))
    );
    Ok(())
}

#[test]
fn fatal_parallel_result_still_records_every_result_of_the_batch() -> Result<(), Box<dyn std::error::Error>> {
    let config = serde_json::from_value(json!({
        "provider":"offline", "model":"gpt-6-luna", "traceId":"trace", "turn":1,
        "maxParallel":2,"tools":["lookup"],"history":[],"useToolScheduler":true,
    }))?;
    let mut run = AgentRun::new(config)?;
    let mut step = run.start()?;
    let calls = [
        json!({
            "type": "block-end", "index": 0,
            "block": {"type":"tool-call","id":"first","name":"lookup","arguments":"{}"},
        }),
        json!({
            "type": "block-end", "index": 1,
            "block": {"type":"tool-call","id":"second","name":"lookup","arguments":"{}"},
        }),
        json!({"type":"finish","reason":{"kind":"tool-calls"}}),
    ];
    step = run.resume(model(&step, &calls)?)?;
    for receipt in [
        json!({"kind":"toolPrepared","preparation":{"kind":"ready","args":1,"mode":"parallel"}}),
        json!({"kind":"toolStarted"}),
        json!({"kind":"toolPrepared","preparation":{"kind":"ready","args":2,"mode":"parallel"}}),
        json!({"kind":"toolStarted"}),
        json!({
            "kind":"toolsSettled",
            "results":[
                {"slot":0,"outcome":{"kind":"result","result":{"value":"committed"}}},
                {"slot":1,"outcome":{"kind":"fault","error":7,"disposition":"fatal"}}
            ]
        }),
    ] {
        let effect = serde_json::to_value(step.effects.first().ok_or("expected effect")?)?;
        let id = effect.get("id").ok_or("expected effect ID")?;
        let mut receipt = receipt;
        receipt
            .as_object_mut()
            .ok_or("expected receipt")?
            .insert("id".into(), id.clone());
        step = run.resume(serde_json::from_value(json!([receipt]))?)?;
    }
    assert_eq!(
        step.history.iter().filter_map(result_call_id).collect::<Vec<_>>(),
        [json!("first"), json!("second")]
    );
    assert_eq!(
        serde_json::to_value(step.done)?.get("reason"),
        Some(&json!({"kind":"host-failure","error":7}))
    );
    Ok(())
}
