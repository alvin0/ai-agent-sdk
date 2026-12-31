use crate::run_engine::{
    AgentRun,
    lifecycle_hooks::{dispatch::Registry, work::Run},
};
use serde_json::{Value, json};
type Error = Box<dyn std::error::Error>;

fn agent() -> Result<AgentRun, Error> {
    let mut run = AgentRun::new(serde_json::from_value(json!({
        "provider":"offline","model":"gpt-6-luna","turn":1,"traceId":"trace","history":[],
        "tools":["read"],"maxParallel":1,"hooks":{"beforeStep":true},"useToolScheduler":true,
        "toolPolicy":[{"id":0,"before":true,"around":true,"after":true,"permission":false,"denied":false}]
    }))?)?;
    let metadata = serde_json::from_value(json!([
        {"registration":{"id":0,"event":"PreToolUse","onFailure":"block","background":false}}
    ]))?;
    let registry = Registry::capture(metadata).map_err(|_| "invalid fixture")?;
    run.lifecycle = Some(Box::new(Run::new(
        registry.into(),
        Default::default(),
        Default::default(),
        ("run", "session"),
    )));
    Ok(run)
}

fn answer(effect: &Value, second: bool) -> Result<Value, Error> {
    let row = match effect.get("kind").and_then(Value::as_str) {
        Some("beforeStep") => json!({"kind":"stepDecision","decision":null}),
        Some("model") if !second => json!({"kind":"model","eof":true,"chunks":[
            {"type":"tool-call-delta","index":0,"id":"c","name":"read","argumentsDelta":"{}"},
            {"type":"finish","reason":{"kind":"tool-calls"}}]}),
        Some("model") => json!({"kind":"model","eof":true,"chunks":[
            {"type":"block-end","index":0,"block":{"type":"text","text":"done"}},
            {"type":"finish","reason":{"kind":"stop"}}]}),
        Some("prepareTool") => json!({"kind":"toolPrepared","preparation":{"kind":"ready","args":7,"mode":false}}),
        Some("toolPolicy") if effect.pointer("/actions/0/kind") == Some(&json!("hook")) => {
            assert_eq!(effect.pointer("/actions/0/wave/event"), Some(&json!("PreToolUse")));
            json!({"kind":"toolPolicy","receipts":[{"kind":"hook","reply":{"receipts":[
                {"id":0,"result":{"kind":"returned","output":{"decision":"allow"}}}
            ]}}]})
        }
        Some("toolPolicy") => {
            assert_eq!(effect.pointer("/actions/0/policy"), Some(&json!(0)));
            json!({"kind":"toolPolicy","receipts":[{"kind":"return","invocation":0,"epoch":1,
                "verdict":{"kind":"decision","value":{"kind":"allow"}}}]})
        }
        Some("startTool") => {
            assert_eq!(effect.get("around"), Some(&json!([0])));
            assert_eq!(effect.get("args"), Some(&json!(7)));
            json!({"kind":"toolStarted"})
        }
        Some("settleTools") => {
            let result: Value = serde_json::from_str(&crate::run_engine::body_result(r#"{"value":"hello"}"#)?)?;
            json!({"kind":"toolsSettled","results":[{"slot":0,"outcome":{"kind":"returned","result":result}}]})
        }
        Some("toolAfter") => {
            assert_eq!(effect.get("policies"), Some(&json!([0])));
            assert_eq!(effect.pointer("/result/value"), Some(&json!("hello")));
            json!({"kind":"toolAfter","review":{"kind":"return","value":{"kind":"accept"}}})
        }
        _ => return Err(format!("unexpected effect {effect}").into()),
    };
    Ok(row)
}

#[test]
fn turn_through_callback_port() -> Result<(), Error> {
    let mut run = agent()?;
    let mut step = run.start()?;
    let mut order = Vec::new();
    for _ in 0..16 {
        if step.done.is_some() {
            break;
        }
        let effect = serde_json::to_value(step.effects.first().ok_or("no effect")?)?;
        let mut reply = answer(&effect, order.contains(&json!("model")))?;
        order.push(effect.get("kind").cloned().ok_or("missing effect kind")?);
        reply
            .as_object_mut()
            .ok_or("missing receipt")?
            .insert("id".into(), effect.get("id").cloned().ok_or("id")?);
        step = run.resume(serde_json::from_value(json!([reply]))?)?;
    }
    assert!(step.done.is_some());
    assert_eq!(
        json!(order),
        json!([
            "beforeStep",
            "model",
            "prepareTool",
            "toolPolicy",
            "toolPolicy",
            "startTool",
            "settleTools",
            "toolAfter",
            "beforeStep",
            "model"
        ])
    );
    Ok(())
}

#[test]
fn callback_descriptors_classify_each_sibling_after_the_previous_launch() -> Result<(), Error> {
    let mut run = AgentRun::new(serde_json::from_value(json!({
        "provider":"offline","model":"gpt-6-luna","turn":1,"traceId":"trace","history":[],
        "tools":[{"name":"read","classifyConcurrency":true}],"maxParallel":2,"useToolScheduler":true
    }))?)?;
    let mut step = run.start()?;
    let prepare = |args| json!({"kind":"toolPrepared","preparation":{"kind":"ready","args":args,"mode":"parallel"}});
    let calls = json!({"kind":"model","eof":true,"chunks":[
        {"type":"tool-call-delta","index":0,"id":"a","name":"read","argumentsDelta":"{}"},
        {"type":"tool-call-delta","index":1,"id":"b","name":"read","argumentsDelta":"{}"},
        {"type":"finish","reason":{"kind":"tool-calls"}}]});
    for (kind, announced, mut receipt) in [
        ("model", None, calls),
        ("prepareTool", None, prepare(1)),
        ("startTool", Some("a"), json!({"kind":"toolStarted"})),
        ("prepareTool", None, prepare(2)),
    ] {
        let effect = serde_json::to_value(step.effects.first().ok_or("expected an effect")?)?;
        assert_eq!(effect.get("kind"), Some(&json!(kind)));
        assert_eq!(announced_call(&step), announced);
        receipt
            .as_object_mut()
            .ok_or("receipt")?
            .insert("id".into(), effect.get("id").cloned().ok_or("id")?);
        step = run.resume(serde_json::from_value(json!([receipt]))?)?;
    }
    let effect = serde_json::to_value(step.effects.first().ok_or("expected a body")?)?;
    assert_eq!(effect.get("kind"), Some(&json!("startTool")));
    assert_eq!(announced_call(&step), Some("b"));
    Ok(())
}

fn announced_call(step: &crate::run_engine::Step) -> Option<&str> {
    let mut calls = step.events.iter().filter_map(|event| match event {
        crate::run_engine::Event::ToolCall { call, .. } => Some(call.call_id.as_str()),
        _ => None,
    });
    let first = calls.next();
    assert!(calls.next().is_none());
    first
}

#[test]
fn lifecycle_stop_precedes_signal_poll() {
    let signal = std::cell::Cell::new(0);
    let check = || {
        signal.set(signal.get() + 1);
        Err::<(), _>("aborted")
    };
    assert_eq!(super::check_running(true, || Err("stopped"), check), Err("stopped"));
    assert_eq!(signal.get(), 0);
    assert_eq!(super::check_running(false, || Err("stopped"), check), Err("aborted"));
    assert_eq!(signal.get(), 1);
}
