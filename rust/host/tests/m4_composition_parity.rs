use ai_agent_sdk::{
    TokioHost,
    core::{
        catalog_cache::{CacheAction, CatalogCache},
        composition::{dispatch, tool_result_status},
        io::{AbortSignal, Host, HostError},
    },
};
use serde_json::{Value, json};
use std::{cell::Cell, error::Error, io, rc::Rc};

fn recording() -> Result<Value, Box<dyn Error>> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/parity/composition/m4-glue.json"
    );
    Ok(serde_json::from_str(&std::fs::read_to_string(path)?)?)
}

fn missing() -> io::Error {
    io::Error::other("Missing composition glue fixture field")
}

fn policy(name: &str, input: &Value) -> Result<Value, Value> {
    dispatch(name, input, &mut |_, _| Ok(Value::Null))
}

fn json_error(error: Value) -> io::Error {
    io::Error::other(error.to_string())
}

#[test]
fn native_tool_admission_and_log_priority_match_typescript() -> Result<(), Box<dyn Error>> {
    let recording = recording()?;
    let inputs = recording
        .pointer("/native/input")
        .and_then(Value::as_array)
        .ok_or_else(missing)?;
    let tools = inputs
        .iter()
        .map(|input| policy("nativeToolConfig", input))
        .collect::<Result<Vec<_>, _>>()
        .map_err(json_error)?;
    assert_eq!(recording.pointer("/native/tools"), Some(&json!(tools)));
    let rejected = policy(
        "nativeToolConfig",
        &json!({"type":"native","name":"web-search","maxUses":-1}),
    );
    assert_eq!(rejected.err().as_ref(), recording.pointer("/native/invalid"));
    let choice = policy("nativeToolChoice", &json!({"type":"native","name":"web-search"})).map_err(json_error)?;
    assert_eq!(Some(&choice), recording.pointer("/native/choice"));

    let events = recording.get("events").and_then(Value::as_array).ok_or_else(missing)?;
    for event in events {
        let level = event.pointer("/data/level").ok_or_else(missing)?;
        let priority = policy("runtimeLogDecision", &json!([level, "info"])).map_err(json_error)?;
        assert_eq!(Some(&priority), event.get("priority"));
    }
    assert_eq!(
        policy("runtimeLogDecision", &json!(["debug", "info"])).map_err(json_error)?,
        Value::Null
    );
    let status = tool_result_status(true, false, Some("TOOL_DENIED"));
    assert_eq!(
        recording.pointer("/sessionEvents/projected/1/status"),
        Some(&json!(status))
    );
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn catalog_cache_replays_discovery_and_shared_snapshots() -> Result<(), Box<dyn Error>> {
    let recording = recording()?;
    let calls = Rc::new(Cell::new(0));
    let observed = Rc::clone(&calls);
    let models = recording
        .pointer("/catalog/fresh/models")
        .cloned()
        .ok_or_else(missing)?;
    let host = TokioHost::new()?.with_callback("composition.catalog.discover", async move |_, _| {
        let previous = observed.get();
        observed.set(previous + 1);
        if previous == 0 {
            Ok(json!({"state":"fresh","models":models}))
        } else {
            Err(HostError::Callback("discovery failed".into()))
        }
    });
    let signal = AbortSignal::default();
    let mut cache = CatalogCache::new(10.0, 20.0, 3.0, 10.0);
    assert_eq!(cache.reuse(1000.0, false), CacheAction::Refresh);
    let fresh = host.call("composition.catalog.discover", Value::Null, &signal).await?;
    assert_eq!(fresh.get("state"), recording.pointer("/catalog/fresh/state"));
    assert_eq!(fresh.get("models"), recording.pointer("/catalog/fresh/models"));
    let expires = cache.begin_success(1000.0);
    assert_eq!(cache.next_revision(), 1.0);
    cache.commit_success(false, expires);
    assert_eq!(
        Some(&json!(cache.reuse(1000.0, false) == CacheAction::Good)),
        recording.pointer("/catalog/reused")
    );

    for (now, key, revision) in [(1015.0, "stale", 2.0), (1031.0, "unavailable", 3.0)] {
        assert_eq!(cache.reuse(now, true), CacheAction::Refresh);
        assert!(
            host.call("composition.catalog.discover", Value::Null, &signal)
                .await
                .is_err()
        );
        cache.begin_failure(now);
        assert_eq!(cache.next_revision(), revision);
        let state = if cache.can_serve_stale(now) {
            "stale"
        } else {
            "unavailable"
        };
        assert_eq!(recording.pointer(&format!("/catalog/{key}/state")), Some(&json!(state)));
        if key == "stale" {
            assert_eq!(
                Some(&json!(cache.reuse(now, false) == CacheAction::Latest)),
                recording.pointer("/catalog/backedOff")
            );
            assert_eq!(fresh.get("models"), recording.pointer("/catalog/stale/models"));
        }
    }
    assert_eq!(Some(&json!(calls.get())), recording.pointer("/catalog/calls"));
    Ok(())
}
