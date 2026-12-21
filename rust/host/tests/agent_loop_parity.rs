use ai_agent_sdk::{
    TokioHost,
    core::{
        agent_loop,
        agent_mode::{DeepModeDecision, Fact, answer::marker, deep_mode_decision},
        execution::{
            TurnFeedback,
            policy::{RoundDecision, RoundFacts, RoundFinish, turn_steps_available},
        },
        io::{AbortSignal, Host, HostError, Value},
        mode, runtime, tool,
    },
};
use serde_json::json;
use std::{cell::RefCell, error::Error, io, rc::Rc};

type TestResult = Result<(), Box<dyn Error>>;

#[derive(Default)]
struct Run {
    steps: u32,
    blocks: Vec<Value>,
    calls: Vec<Value>,
    events: Vec<&'static str>,
    text: String,
    checked: bool,
    exhausted: bool,
}

fn missing(field: &str) -> HostError {
    HostError::Other(format!("missing fixture field {field}"))
}

fn bridge_fault(value: Value) -> HostError {
    HostError::Callback(value)
}

async fn request_model(round: Vec<Value>, signal: &AbortSignal) -> Result<Vec<Value>, HostError> {
    let model = TokioHost::new()
        .map_err(|error| HostError::Other(error.to_string()))?
        .with_callback("begin", async |_, _| Ok(Value::Null))
        .with_callback("stream", async move |_, _| Ok(json!(round)))
        .with_callback("pipeResult", async |_, _| Ok(Value::Null))
        .with_callback("complete", async |evidence, _| {
            assert_eq!(evidence.get("failed"), Some(&Value::Bool(false)));
            Ok(Value::Null)
        });
    let chunks = RefCell::new(Vec::new());
    runtime::run_call(&model, signal, async |_| {
        let stream = model
            .call("stream", Value::Null, signal)
            .await
            .map_err(ai_agent_sdk::core::io::bridge::callback_error)?;
        *chunks.borrow_mut() = serde_json::from_value(stream).map_err(|error| json!(error.to_string()))?;
        Ok(())
    })
    .await
    .map_err(bridge_fault)?;
    Ok(chunks.into_inner())
}

fn commit_model(run: &mut Run, chunks: Vec<Value>) -> Result<TurnFeedback, HostError> {
    run.steps += 1;
    run.events.push("step-start");
    let finish = chunks
        .iter()
        .find_map(|chunk| chunk.pointer("/reason/kind"))
        .ok_or_else(|| missing("round finish"))?;
    run.blocks = chunks.iter().filter_map(|chunk| chunk.get("block").cloned()).collect();
    let decision = RoundFacts {
        finish: RoundFinish::Other,
        aborted: false,
        usage_required: false,
        has_usage_stop: false,
        has_calls: finish == "tool-calls",
        has_tools: true,
        usage_unavailable: false,
        dedicated_final: false,
    }
    .decide();
    if decision == RoundDecision::Dispatch {
        return Ok(TurnFeedback::Dispatch);
    }
    for text in run.blocks.iter().filter_map(|block| block.get("text")) {
        let text = text.as_str().ok_or_else(|| missing("text"))?;
        if !marker::check(&text.encode_utf16().collect::<Vec<_>>(), 1) {
            run.text = text.into();
        }
    }
    run.events.push("step-end");
    Ok(TurnFeedback::Stop)
}

fn add_tool() -> Result<TokioHost, Box<dyn Error>> {
    Ok(TokioHost::new()?.with_callback("execute", async |args, _| {
        let a = args.get("a").and_then(Value::as_i64).ok_or_else(|| missing("a"))?;
        let b = args.get("b").and_then(Value::as_i64).ok_or_else(|| missing("b"))?;
        Ok(json!({ "sum": a + b }))
    }))
}

async fn dispatch(
    host: &TokioHost,
    run: &RefCell<Run>,
    signal: &AbortSignal,
    recorded_result: &Value,
) -> Result<Value, HostError> {
    let calls = std::mem::take(&mut run.borrow_mut().blocks);
    for block in calls {
        let args = block
            .get("arguments")
            .and_then(Value::as_str)
            .ok_or_else(|| missing("tool arguments"))?;
        let args: Value = serde_json::from_str(args).map_err(|error| HostError::Other(error.to_string()))?;
        run.borrow_mut().events.push("tool-call");
        if block.get("name").is_some_and(|name| name == "add") {
            let result = tool::call(host, signal, tool::Callback::Execute, args.clone()).await?;
            assert_eq!(Some(&result), recorded_result.pointer("/result/value"));
            run.borrow_mut().calls.push(args);
        } else {
            run.borrow_mut().checked = true;
        }
        run.borrow_mut().events.push("tool-result");
    }
    run.borrow_mut().events.push("step-end");
    Ok(json!(TurnFeedback::Continue as u8))
}

async fn request_feedback(
    model: &RefCell<Run>,
    rounds: &[Vec<Value>],
    limit: f64,
    signal: &AbortSignal,
) -> Result<Value, HostError> {
    let steps = model.borrow().steps;
    if !turn_steps_available(true, f64::from(steps), limit, signal.is_aborted()) {
        model.borrow_mut().exhausted = true;
        return Ok(json!(TurnFeedback::Stop as u8));
    }
    let index = usize::try_from(steps).map_err(|_| missing("step index"))?;
    let round = rounds.get(index).cloned().ok_or_else(|| missing("model round"))?;
    let chunks = request_model(round, signal).await?;
    let decision = commit_model(&mut model.borrow_mut(), chunks)?;
    Ok(json!(decision as u8))
}

fn completion_feedback(run: &Run, deep: bool, limit: f64) -> Result<Value, HostError> {
    let decision = deep_mode_decision(
        |fact| {
            Ok::<_, HostError>(match fact {
                Fact::Completed => f64::from(u8::from(!run.exhausted)),
                Fact::CanContinue => f64::from(u8::from(f64::from(run.steps) < limit)),
                Fact::HasCompletion => f64::from(u8::from(run.checked)),
                Fact::HasText => f64::from(u8::from(!run.text.is_empty())),
                Fact::IncrementAnswers => 1.0,
                _ => 0.0,
            })
        },
        3.0,
    )?;
    let next = if deep && decision == DeepModeDecision::PromptWithDraft {
        TurnFeedback::Continue
    } else {
        TurnFeedback::Stop
    };
    Ok(json!(next as u8))
}

struct ReplayLimit {
    steps: f64,
    deep: bool,
}

fn replay_host(
    run: &Rc<RefCell<Run>>,
    rounds: Vec<Vec<Value>>,
    limit: ReplayLimit,
    result: Value,
) -> Result<TokioHost, Box<dyn Error>> {
    let model = Rc::clone(run);
    let tools = Rc::clone(run);
    let completion = Rc::clone(run);
    let finish = Rc::clone(run);
    let tool_host = add_tool()?;
    Ok(TokioHost::new()?
        .with_callback("start", async |_, _| Ok(Value::Null))
        .with_callback("requestWorkRound", async move |_, signal| {
            request_feedback(&model, &rounds, limit.steps, &signal).await
        })
        .with_callback("dispatchTools", async move |_, signal| {
            dispatch(&tool_host, &tools, &signal, &result).await
        })
        .with_callback("openFinalizeWindow", async |_, _| Ok(json!(TurnFeedback::Stop as u8)))
        .with_callback("beforeCompletion", async |_, _| Ok(json!(TurnFeedback::Stop as u8)))
        .with_callback("ensureTerminalAnswer", async |_, _| {
            Ok(json!(TurnFeedback::Continue as u8))
        })
        .with_callback("afterTurn", async move |_, _| {
            completion_feedback(&completion.borrow(), limit.deep, limit.steps)
        })
        .with_callback("recheckTerminalAnswer", async |_, _| {
            Ok(json!(TurnFeedback::Stop as u8))
        })
        .with_callback("finish", async move |yielded, _| {
            assert_eq!(yielded, Value::Bool(false));
            finish.borrow_mut().events.push("agent-end");
            Ok(Value::Null)
        })
        .with_callback("recover", async |error, _| Err(bridge_fault(error)))
        .with_callback("report", async |_, _| Ok(Value::Null))
        .with_callback("close", async |_, _| Ok(Value::Null)))
}

fn assert_system_instructions(requests: &[Value], mode: &str) {
    let system = format!(
        "Give the answer as RESULT=<sum>.\n\n{}",
        mode::instructions(mode, false)
    );
    assert!(
        requests
            .iter()
            .all(|request| request.get("system").and_then(Value::as_str) == Some(&system))
    );
}

async fn replay(fixture: &Value) -> TestResult {
    let array = |key| fixture.get(key).and_then(Value::as_array).ok_or_else(|| missing(key));
    let rounds: Vec<Vec<Value>> = serde_json::from_value(json!(array("rounds")?))?;
    let requests = array("requests")?;
    let events = array("events")?;
    let limit = fixture
        .get("maxTurns")
        .and_then(Value::as_f64)
        .ok_or_else(|| missing("maxTurns"))?;
    let mode = fixture
        .get("mode")
        .and_then(Value::as_str)
        .ok_or_else(|| missing("mode"))?;
    assert_system_instructions(requests, mode);

    let run = Rc::new(RefCell::new(Run::default()));
    let result = events
        .iter()
        .find(|event| event.get("type").is_some_and(|kind| kind == "tool-result"))
        .ok_or_else(|| missing("tool-result"))?
        .clone();
    let limit = ReplayLimit {
        steps: limit,
        deep: mode == "deep",
    };
    let host = replay_host(&run, rounds, limit, result)?;

    agent_loop::run(&host, &AbortSignal::default())
        .await
        .map_err(|error| io::Error::other(error.to_string()))?;
    let run = run.borrow();
    let expected_events: Vec<&str> = events
        .iter()
        .filter_map(|event| event.get("type").and_then(Value::as_str))
        .filter(|kind| {
            matches!(
                *kind,
                "step-start" | "step-end" | "tool-call" | "tool-result" | "agent-end"
            )
        })
        .collect();
    let expected_outcome = events
        .last()
        .and_then(|event| event.get("outcome"))
        .ok_or_else(|| missing("outcome"))?;
    assert_eq!(run.events, expected_events);
    assert_eq!(json!(run.calls), json!(array("calls")?));
    assert_eq!(usize::try_from(run.steps)?, requests.len());
    assert_eq!(Some(&json!(run.text)), expected_outcome.get("text"));
    assert_eq!(run.checked, expected_outcome.get("completion").is_some());
    assert_eq!(
        run.exhausted,
        expected_outcome
            .pointer("/reason/kind")
            .is_some_and(|kind| kind == "budget-exhausted")
    );
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn replays_agent_steps_through_tokio_host() -> TestResult {
    let cases: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/agent-loop/typescript.json"
    ))?;
    for fixture in &cases {
        replay(fixture).await?;
    }
    Ok(())
}
