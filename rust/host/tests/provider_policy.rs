use ai_agent_sdk::{
    TokioHost,
    core::{
        http::{SseLimits, parse_sse},
        io::{AbortSignal, ByteStream, Host, HostError},
        provider_http::{policy::dispatch, run_operation},
    },
};
use serde_json::{Value, json};
use std::{cell::Cell, collections::VecDeque, error::Error, io, rc::Rc};

type TestResult = Result<(), Box<dyn Error>>;

fn invalid(message: &str) -> io::Error {
    io::Error::other(message)
}

fn effect(kind: &str, _: Value) -> Result<Value, ai_agent_sdk::core::provider_http::policy::Fault> {
    assert!(kind.is_empty(), "unexpected effect {kind}");
    Ok(Value::Null)
}

fn compare(record: &Value, result: Result<Value, ai_agent_sdk::core::provider_http::policy::Fault>) -> TestResult {
    let result = result
        .map_err(serde_json::to_value)
        .map_err(|fault| fault.unwrap_or_default());
    if let Some(error) = record.get("error") {
        assert_eq!(result.as_ref().err(), Some(error), "{record}");
    } else {
        assert_eq!(result.as_ref().ok(), record.get("output"), "{record}");
    }
    Ok(())
}

#[test]
fn replays_typescript_provider_policy() -> TestResult {
    let records: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/provider-http/policy.json"))?;
    for record in records {
        let operation = record
            .get("operation")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("operation"))?;
        let input = record.get("input").ok_or_else(|| invalid("input"))?;
        compare(&record, dispatch(operation, input, &mut effect))?;
    }
    Ok(())
}

struct FixtureBody(VecDeque<Vec<u8>>);

impl ByteStream for FixtureBody {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, HostError> {
        Ok(self.0.pop_front())
    }
}

async fn standalone(input: &Value) -> Result<Value, Box<dyn Error>> {
    let activities = Rc::new(Cell::new(0));
    let count = Rc::clone(&activities);
    let host = TokioHost::new()?.with_callback("activity", async move |_, _| {
        count.set(count.get() + 1);
        Ok(Value::Null)
    });
    let mut events = Vec::new();
    let signal = AbortSignal::default();
    let chunks = input
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|chunk| chunk.as_bytes().to_vec())
        .collect();
    parse_sse(
        FixtureBody(chunks),
        (&SseLimits::default(), &signal),
        async || host.call("activity", Value::Null, &signal).await.map(|_| ()),
        async |frame| {
            events.push(frame.event.map_or_else(
                || json!({ "data": frame.data }),
                |name| json!({ "event": name, "data": frame.data }),
            ));
            Ok(())
        },
    )
    .await?;
    Ok(json!({ "events": events, "activities": activities.get() }))
}

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_provider_host_policy() -> TestResult {
    let records: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/provider-http/host-policy.json"
    ))?;
    for record in records {
        let operation = record
            .get("operation")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("operation"))?;
        let input = record.get("input").ok_or_else(|| invalid("input"))?;
        match operation {
            "authScheme" => compare(&record, dispatch("authScheme", &json!([input, "Fixture"]), &mut effect))?,
            "credential" => compare(
                &record,
                dispatch(
                    "credential",
                    &json!([input, "Fixture", "the fixture option"]),
                    &mut effect,
                ),
            )?,
            "runtime" => check_runtime(&record, input)?,
            "standaloneSse" => assert_eq!(record.get("output"), Some(&standalone(input).await?)),
            "loginId" => assert_eq!(record.get("output"), Some(&login_id(input).await?)),
            "refresh" => assert_eq!(record.get("output"), Some(&refresh(input).await?)),
            _ => return Err(invalid("unsupported host fixture").into()),
        }
    }
    Ok(())
}

fn check_runtime(record: &Value, input: &Value) -> TestResult {
    if let Some(auth) = input.get("auth") {
        return compare(
            record,
            dispatch("runtimeAuth", auth.get("kind").unwrap_or_default(), &mut effect),
        );
    }
    if let Some(query) = input.get("query") {
        return compare(record, dispatch("runtimeQuery", query, &mut effect));
    }
    compare(
        record,
        dispatch(
            "mergeHeaders",
            &json!([[{ "layer": "endpoint", "headers": input.get("headers") }]]),
            &mut effect,
        ),
    )
}

async fn login_id(input: &Value) -> Result<Value, Box<dyn Error>> {
    // The runtime digest effect is platform cryptography. Supply the SHA-256 bytes of the fixture.
    let host = TokioHost::new()?.with_callback("digest", async |_, _| {
        Ok(json!([
            179, 204, 4, 117, 187, 120, 165, 2, 96, 152, 133, 142, 152, 137, 172, 246, 102, 211, 16, 98, 213, 19, 211,
            3, 49, 78, 202, 49, 211, 110, 114, 242,
        ]))
    });
    Ok(run_operation(
        &host,
        &AbortSignal::default(),
        &json!({
            "operation": "loginId", "loginId": input.get(0),
        }),
    )
    .await?)
}

async fn refresh(input: &Value) -> Result<Value, Box<dyn Error>> {
    let mut labels = input.as_array().into_iter().flatten().filter_map(Value::as_str);
    let first = labels.next().ok_or_else(|| invalid("first label"))?.to_owned();
    let second = labels.next().ok_or_else(|| invalid("second label"))?.to_owned();
    let (started, waiting) = tokio::sync::oneshot::channel();
    let permit = Cell::new(Some(started));
    let receiver = Cell::new(Some(waiting));
    let trace = Rc::new(std::cell::RefCell::new(Vec::new()));
    let first_trace = Rc::clone(&trace);
    let second_trace = Rc::clone(&trace);
    let leader = TokioHost::new()?
        .with_callback("wait", async |_, _| Ok(Value::Null))
        .with_callback("work", async move |_, _| {
            first_trace.borrow_mut().push(format!("{first}:start"));
            tokio::task::yield_now().await;
            first_trace.borrow_mut().push(format!("{first}:end"));
            if let Some(sender) = permit.take() {
                let _ = sender.send(());
            }
            Ok(Value::Null)
        });
    let follower = TokioHost::new()?
        .with_callback("wait", async move |_, _| {
            if let Some(waiting) = receiver.take() {
                let _ = waiting.await;
            }
            Ok(Value::Null)
        })
        .with_callback("work", async move |_, _| {
            second_trace
                .borrow_mut()
                .extend([format!("{second}:start"), format!("{second}:end")]);
            Ok(Value::Null)
        });
    let signal = AbortSignal::default();
    let operation = json!({ "operation": "refresh" });
    tokio::try_join!(
        run_operation(&leader, &signal, &operation),
        run_operation(&follower, &signal, &operation)
    )?;
    Ok(json!(*trace.borrow()))
}
