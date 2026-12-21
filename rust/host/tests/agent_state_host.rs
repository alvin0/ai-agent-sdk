use ai_agent_sdk::{
    TokioHost,
    core::{
        accounting::estimator_policy,
        io::{AbortSignal, HostError},
        memory::optimizer,
        skill::{discovery, dispatch},
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, collections::HashMap, error::Error, future::ready, rc::Rc};

type TestResult = Result<(), Box<dyn Error>>;

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_estimates() -> TestResult {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/accounting/estimator.json"))?;
    for case in cases {
        let report = get(&case, "report");
        let expected = get(&case, "result");
        let config = serde_json::from_value(json!({ "timeoutMs": 250 }))?;
        let host = estimator_host(get(&case, "estimate").clone(), get(report, "reported").clone())?;
        let result = estimator_policy::run(&host, config, &AbortSignal::default()).await;
        check_estimate(result, expected, get(&case, "errors"))?;
    }
    Ok(())
}

fn check_estimate(result: Result<Value, Value>, expected: &Value, errors: &Value) -> TestResult {
    if get(expected, "usageRequired") == true {
        let failure = result.err().ok_or("recorded rejection")?;
        let cause = errors
            .get(0)
            .and_then(|error| error.get("causeTypes"))
            .and_then(|types| types.get(0));
        assert_eq!(failure.get("name"), cause);
    } else {
        let output = result.map_err(|error| error.to_string())?;
        let accepted = get(expected, "accepted");
        assert_eq!(get(&output, "closed"), get(expected, "closed"));
        let counters = |value: &Value| {
            get(value, "estimated")
                .as_object()
                .into_iter()
                .flatten()
                .map(|(key, count)| (key.clone(), count.as_f64()))
                .collect::<HashMap<_, _>>()
        };
        assert_eq!(counters(&output), counters(accepted));
        assert_eq!(get(&output, "coverage"), get(accepted, "coverage"));
    }
    Ok(())
}

fn estimator_host(estimate: Value, reported: Value) -> Result<TokioHost, Box<dyn Error>> {
    Ok(TokioHost::new()?
        .with_callback("estimateUsage", |_, _| ready(Ok(Value::Null)))
        .with_callback("ledger.usageClosed", |_, _| ready(Ok(json!(false))))
        .with_callback("ledger.estimateCounters", move |_, _| ready(Ok(estimate.clone())))
        .with_callback("ledger.reportedCounters", move |_, _| ready(Ok(reported.clone()))))
}

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_optimizer_observations() -> TestResult {
    let record: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/memory/optimizer.json"))?;
    let entries = get(get(&record, "snapshot"), "entries").as_array().ok_or("entries")?;
    let text = entries
        .iter()
        .filter_map(|entry| get(get(entry, "event"), "result").get("value"))
        .find_map(Value::as_str)
        .ok_or("recorded tool observation")?;
    let options = get(&record, "options");
    let configuration = json!({
        "threshold": get(options, "observationThresholdBytes"), "reductionThreshold": 4096,
        "summaryBytes": get(options, "summaryBytes"), "fullRequests": get(options, "fullRequests"),
        "maxObservations": 64, "hasReducer": false,
        "observations": [{"key":"observation", "toolName":"dump", "callId":"dump", "text":text}],
    });
    let state = Rc::new(RefCell::new(Value::Null));
    let packs = Rc::new(RefCell::new(0_u32));
    let host = optimizer_host(state.clone(), packs.clone())?;
    for expected in get(&record, "rounds").as_array().ok_or("rounds")? {
        let request = serde_json::from_value(configuration.clone())?;
        let patches = optimizer::project(&host, request, &AbortSignal::default())
            .await
            .map_err(|error| error.to_string())?;
        let actual = patches
            .get(0)
            .and_then(|patch| patch.get(1))
            .and_then(Value::as_str)
            .unwrap_or(text);
        assert_eq!(Some(actual), expected.as_str());
        if let Some(exposures) = state.borrow_mut().get_mut("exposures") {
            *exposures = json!(exposures.as_u64().unwrap_or_default() + 1);
        }
    }
    assert_eq!(
        get(get(&record, "metrics"), "packedObservations"),
        &json!(*packs.borrow())
    );
    Ok(())
}

fn optimizer_host(state: Rc<RefCell<Value>>, packs: Rc<RefCell<u32>>) -> Result<TokioHost, Box<dyn Error>> {
    let read = state.clone();
    Ok(TokioHost::new()?
        .with_callback("optimizer.readState", move |_, _| {
            let record = read.borrow();
            ready(Ok(json!({ "size": u8::from(!record.is_null()), "record": *record })))
        })
        .with_callback("optimizer.storeState", move |input: Value, _| {
            *state.borrow_mut() = input.get(1).cloned().unwrap_or_default();
            ready(Ok(Value::Null))
        })
        .with_callback("optimizer.save", |input: Value, _| {
            let text = input.get(0).and_then(Value::as_str).unwrap_or_default();
            ready(Ok(json!({ "bytes": text.len(), "locator": "spill:dump:1",
                "retrieval": concat!(
                    "Call read_tool_output with locator \"spill:dump:1\"",
                    " to read the rest, or with a pattern to search it."
                ) })))
        })
        .with_callback("optimizer.retained", |_, _| ready(Ok(json!(true))))
        .with_callback("optimizer.diagnosticLines", |_, _| ready(Ok(json!([]))))
        .with_callback("optimizer.metric", move |name: Value, _| {
            assert_eq!(name, "packedObservations");
            *packs.borrow_mut() += 1;
            ready(Ok(Value::Null))
        }))
}

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_skill_discovery() -> TestResult {
    let record: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/skill/discovery.json"))?;
    let revisions = get(&record, "revisions").as_array().ok_or("revisions")?;
    let expected = get(&record, "steps").as_array().ok_or("steps")?;
    let state = Rc::new(RefCell::new(Catalog::default()));
    for (revision, step) in revisions.iter().zip(expected) {
        let config = serde_json::from_value(json!({ "count": 2, "empty": false }))?;
        let host = discovery_host(state.clone(), revision.clone())?;
        let result = discovery::run(&host, config, &AbortSignal::default()).await;
        assert_eq!(result.err().as_ref(), step.get("error"));
        let mut catalog = state.borrow_mut();
        let retained = catalog
            .current
            .iter()
            .map(|(id, description)| json!([id, description]))
            .collect::<Vec<_>>();
        let mut retained = retained;
        retained.sort_by(|left, right| {
            left.get(0)
                .and_then(Value::as_str)
                .cmp(&right.get(0).and_then(Value::as_str))
        });
        assert_eq!(json!(retained), *get(step, "retained"));
        if catalog.discoveries == 1 {
            catalog.active = true;
        }
        assert_eq!(json!(catalog.active), *get(step, "activated"));
        catalog.next.clear();
    }
    assert_eq!(
        Some(state.borrow().discoveries),
        get(&record, "sources").as_array().map(Vec::len)
    );
    Ok(())
}

#[derive(Default)]
struct Catalog {
    current: HashMap<String, String>,
    next: HashMap<String, String>,
    active: bool,
    discoveries: usize,
}

impl Catalog {
    fn commit(&mut self) -> Result<Value, HostError> {
        dispatch("catalogCommit", &json!(["direct", "remote"]), &mut |kind, id| {
            let id = id.as_str().unwrap_or_default();
            let result = match kind {
                "exists" => json!(self.next.contains_key(id)),
                "active" if self.active => json!(["remote"]),
                "matches" => json!(self.current.get(id) == self.next.get(id)),
                "retire" => {
                    self.active = false;
                    Value::Null
                }
                "publish" => {
                    self.current = self.next.clone();
                    Value::Null
                }
                _ => Value::Null,
            };
            Ok(result)
        })
        .map_err(HostError::Callback)
    }
}

fn discovery_host(state: Rc<RefCell<Catalog>>, revision: Value) -> Result<TokioHost, Box<dyn Error>> {
    let direct = state.clone();
    let remote = state.clone();
    Ok(TokioHost::new()?
        .with_callback("catalog.source", |slot: Value, _| {
            ready(Ok(json!(if slot.as_u64() == Some(0) { "legacy" } else { "skill" })))
        })
        .with_callback("catalog.direct", move |_, _| {
            direct
                .borrow_mut()
                .next
                .insert("direct".into(), "Direct instructions".into());
            ready(Ok(Value::Null))
        })
        .with_callback("catalog.legacy", move |_, _| {
            let mut catalog = remote.borrow_mut();
            catalog.discoveries += 1;
            if let Some(description) = revision
                .get(0)
                .and_then(|candidate| candidate.get("description"))
                .and_then(Value::as_str)
            {
                catalog.next.insert("remote".into(), description.into());
            }
            ready(Ok(Value::Null))
        })
        .with_callback("catalog.commit", move |_, _| ready(state.borrow_mut().commit())))
}

fn get<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}
