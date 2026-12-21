use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, Host, HostError, Value},
        model_limits::default_output,
        registry_topology::RegistryTopology,
        runtime::policy::decide,
    },
};
use serde_json::json;
use std::{
    cell::{Cell, RefCell},
    convert::Infallible,
    error::Error,
    io,
    rc::Rc,
};

type Events = Rc<RefCell<Vec<Value>>>;

fn host(events: &Events) -> Result<TokioHost, Box<dyn Error>> {
    let listed = Rc::clone(events);
    let resolved = Rc::clone(events);
    let streamed = Rc::clone(events);
    Ok(TokioHost::new()?
        .with_callback("listModels", async move |request, _| {
            listed.borrow_mut().push(json!(["list", label(&request), true]));
            Ok(json!([{ "provider": "route", "id": "sample", "name": label(&request) }]))
        })
        .with_callback("resolveModel", async move |request, _| {
            let model = request.get("model");
            resolved
                .borrow_mut()
                .push(json!(["resolve", label(&request), model, request.get("caller")]));
            if model.and_then(Value::as_str) == Some("broken") {
                return Err(HostError::Callback(
                    json!({ "label": "adapter lookup failed", "handle": 17 }),
                ));
            }
            Ok(json!({ "defaultMaxTokens": 25 }))
        })
        .with_callback("stream", async move |request, _| {
            streamed.borrow_mut().push(json!([
                "stream",
                label(&request),
                request.get("maxTokens"),
                request.get("agent")
            ]));
            Ok(Value::Null)
        }))
}

fn label(request: &Value) -> &'static str {
    if request.get("adapter").and_then(Value::as_u64) == Some(1) {
        "first"
    } else {
        "second"
    }
}

async fn metadata(host: &TokioHost, signal: &AbortSignal, adapter: u32, caller: bool) -> Result<Value, HostError> {
    host.call(
        "resolveModel",
        json!({ "adapter": adapter, "model": "sample", "caller": caller }),
        signal,
    )
    .await
}

async fn stream(
    host: &TokioHost,
    signal: &AbortSignal,
    selected: (u32, &Value),
    agent: Value,
) -> Result<Value, Box<dyn Error>> {
    let (adapter, metadata) = selected;
    let cap = default_output(
        metadata
            .get("defaultMaxTokens")
            .and_then(Value::as_f64)
            .unwrap_or(f64::INFINITY),
        f64::INFINITY,
        100.0,
    );
    let cap = serde_json::from_str::<Value>(&cap.to_string())?;
    Ok(host
        .call(
            "stream",
            json!({ "adapter": adapter, "maxTokens": cap, "agent": agent }),
            signal,
        )
        .await?)
}

fn dispatch(used: &Cell<bool>) -> Result<u32, Infallible> {
    let status = decide(4, |fact| {
        Ok::<_, Infallible>(if fact == 0 { u32::from(used.get()) } else { 1 })
    })?;
    if status == 0 {
        used.set(true);
    }
    Ok(status)
}

#[tokio::test(flavor = "current_thread")]
async fn replays_registry_lookup_and_prepared_generation() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/runtime/model-registry-js-glue.json"
    ))?;
    let events = Events::default();
    let host = host(&events)?;
    let signal = AbortSignal::default();
    let mut routes = RegistryTopology::default();
    assert_eq!(routes.set(1, 1), 0);
    let selected = routes.get(1);
    let listed = host.call("listModels", json!({ "adapter": selected }), &signal).await?;
    assert_eq!(Some(&listed), fixture.get("listed"));
    host.call("listModels", json!({ "adapter": selected }), &signal).await?;
    let prepared = metadata(&host, &signal, selected, true).await?;
    let thrown = host
        .call(
            "resolveModel",
            json!({ "adapter": selected, "model": "broken", "caller": true }),
            &signal,
        )
        .await;
    assert!(matches!(thrown, Err(HostError::Callback(error)) if error.get("handle") == Some(&json!(17))));
    assert_eq!(fixture.get("identity"), Some(&Value::Bool(true)));
    assert_eq!(routes.remove(1, selected), selected);
    assert_eq!(routes.set(1, 2), 0);
    let used = Cell::new(false);
    assert_eq!(dispatch(&used)?, 0);
    stream(&host, &signal, (selected, &prepared), json!("fixture-agent")).await?;
    assert_eq!(dispatch(&used)?, 1);
    let current = routes.get(1);
    let current_info = metadata(&host, &signal, current, false).await?;
    stream(&host, &signal, (current, &current_info), Value::Null).await?;
    assert_eq!(
        fixture.get("secondDispatch").and_then(Value::as_str),
        Some("INVALID_PREPARED_CALL")
    );
    let expected = fixture
        .get("events")
        .and_then(Value::as_array)
        .ok_or_else(|| io::Error::other("missing registry effects"))?;
    let lookup_events: Vec<_> = expected
        .iter()
        .filter(|row| matches!(row.get(0).and_then(Value::as_str), Some("list" | "resolve" | "stream")))
        .cloned()
        .collect();
    assert_eq!(*events.borrow(), lookup_events);
    Ok(())
}
