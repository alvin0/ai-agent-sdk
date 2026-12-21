use ai_agent_sdk::{
    TokioHost,
    core::{
        accounting::{
            UsageCounters,
            policy::{Boundary, delivery_plan},
        },
        io::{AbortSignal, Host, HostError, Value},
        runtime::{policy, run_call},
    },
};
use serde_json::json;
use std::{cell::RefCell, convert::Infallible, error::Error, io, rc::Rc};

const FAILURE: &str = "fixture failure";

#[derive(Default)]
struct Record {
    effects: Vec<&'static str>,
    chunks: Vec<String>,
    duration: u16,
    first_output: Option<u16>,
    usage: Option<UsageCounters>,
    sent: bool,
    exhausted: bool,
    status: &'static str,
}

fn record_read(record: &mut Record, scenario: &str) -> Result<Value, HostError> {
    record.effects.push("read");
    record.duration += 7;
    match record.chunks.len() {
        0 => Ok(json!("text-delta")),
        _ if scenario == "read-error" => Err(HostError::Callback(json!({ "message": FAILURE }))),
        1 => Ok(json!("usage")),
        2 => Ok(json!("finish")),
        _ => Ok(Value::Null),
    }
}

fn capture(record: &mut Record, value: &str) {
    if policy::call_output(value) && record.first_output.is_none() {
        record.first_output = Some(record.duration);
    }
    if value == "usage" {
        record.usage = Some(UsageCounters {
            input_tokens: Some(4.0),
            output_tokens: Some(2.0),
            ..UsageCounters::default()
        });
    }
    if value == "finish" {
        record.status = "success";
    }
    record.chunks.push(value.into());
}

fn host(name: &str, record: &Rc<RefCell<Record>>) -> Result<TokioHost, Box<dyn Error>> {
    let (open_name, read_name) = (name.to_owned(), name.to_owned());
    let open = Rc::clone(record);
    let read = Rc::clone(record);
    let close = Rc::clone(record);
    Ok(TokioHost::new()?
        .with_callback("begin", async move |_, _| {
            let mut record = open.borrow_mut();
            record.effects.push("begin");
            if open_name == "open-error" {
                return Err(HostError::Callback(json!({ "message": FAILURE })));
            }
            record.sent = true;
            Ok(Value::Null)
        })
        .with_callback("read", async move |_, _| {
            record_read(&mut read.borrow_mut(), &read_name)
        })
        .with_callback("pipeResult", async |_, _| Ok(Value::Null))
        .with_callback("complete", async move |value, _| {
            let mut record = close.borrow_mut();
            if value.get("failed") == Some(&Value::Bool(true)) {
                record.status = "error";
            } else if !record.exhausted {
                record.status = "aborted";
            }
            if record.sent && !record.exhausted {
                record.effects.push("close");
            }
            Ok(Value::Null)
        }))
}

async fn replay(name: &str) -> Result<Value, Box<dyn Error>> {
    let record = Rc::new(RefCell::new(Record::default()));
    let host = host(name, &record)?;
    let signal = AbortSignal::default();
    let outcome = if name == "throw" {
        record.borrow_mut().status = "error";
        Err(json!({ "message": FAILURE }))
    } else {
        run_call(&host, &signal, async |_| {
            pull(&host, &signal, &record, name == "return").await
        })
        .await
    };
    report(name, &record.borrow(), outcome)
}

async fn pull(
    host: &TokioHost,
    signal: &AbortSignal,
    record: &RefCell<Record>,
    stop_after_read: bool,
) -> Result<(), Value> {
    loop {
        let chunk = host
            .call("read", Value::Null, signal)
            .await
            .map_err(|error| match error {
                HostError::Callback(value) => value,
                other => json!({ "unexpected": other.to_string() }),
            })?;
        let Some(kind) = chunk.as_str() else {
            record.borrow_mut().exhausted = true;
            return Ok(());
        };
        capture(&mut record.borrow_mut(), kind);
        if stop_after_read {
            return Ok(());
        }
    }
}

type RecordedUsage = (&'static str, serde_json::Map<String, Value>);

fn usage(record: &Record) -> Result<RecordedUsage, Box<dyn Error>> {
    let validated = record.usage.map(|usage| usage.validate(true));
    let coverage = policy::decide(5, |fact| {
        Ok::<_, Infallible>(match fact {
            2 => validated.map_or(0, |row| if row.complete { 2 } else { 1 }),
            3 if !record.sent => 1,
            _ => 0,
        })
    })?;
    let mut reported = serde_json::Map::new();
    if let Some(row) = validated {
        for (key, counter) in [
            ("inputTokens", row.counters.input_tokens),
            ("outputTokens", row.counters.output_tokens),
            ("totalTokens", row.counters.total_tokens),
        ] {
            if let Some(count) = counter {
                reported.insert(key.into(), number_value(count)?);
            }
        }
    }
    let coverage = match coverage {
        2 => "complete",
        3 => "not-applicable",
        _ => "missing",
    };
    Ok((coverage, reported))
}

fn report(name: &str, record: &Record, outcome: Result<(), Value>) -> Result<Value, Box<dyn Error>> {
    let (coverage, reported) = usage(record)?;
    let delivery = delivery_plan(Boundary::LocalDurable, false, 0.0, 0.0);
    assert_eq!(delivery.required, Boundary::LocalDurable);
    let mut report = json!({
        "status": record.status,
        "dispatchState": if record.sent { "unknown" } else { "not-sent" },
        "coverage": coverage,
        "reported": reported,
        "durationMs": record.duration,
        "delivery": {
            "mode": "audit", "requiredBoundary": "local-durable", "reachedBoundary": "local-durable",
            "complete": delivery.complete, "acceptedCritical": 2, "rejectedCritical": 0, "pendingCritical": 0,
        },
    });
    if let Some(first) = record.first_output {
        let object = report
            .as_object_mut()
            .ok_or_else(|| io::Error::other("expected call report"))?;
        object.insert(
            "firstOutputMs".into(),
            number_value(policy::call_first_output_ms(
                0.0,
                f64::from(first),
                f64::from(record.duration),
            ))?,
        );
    }
    let mut result = json!({
        "scenario": name, "effects": record.effects, "chunks": record.chunks, "report": report,
        "observation": ["open:sdk.model.call", "capture:start", &format!("span:{}", record.status), "checkpoint:end"],
    });
    if let Err(error) = outcome {
        let object = result
            .as_object_mut()
            .ok_or_else(|| io::Error::other("expected recording"))?;
        object.insert("errorIdentity".into(), json!(error == json!({ "message": FAILURE })));
    }
    Ok(result)
}

fn number_value(number: f64) -> Result<Value, serde_json::Error> {
    serde_json::from_str(&number.to_string())
}

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_model_calls() -> Result<(), Box<dyn Error>> {
    let expected: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/runtime/model-call-js-glue.json"
    ))?;
    for row in expected {
        let name = row
            .get("scenario")
            .and_then(Value::as_str)
            .ok_or_else(|| io::Error::other("fixture scenario missing"))?;
        assert_eq!(replay(name).await?, row, "{name}");
    }
    Ok(())
}
