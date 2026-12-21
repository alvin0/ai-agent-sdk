use ai_agent_sdk::{
    TokioHost,
    core::{io::AbortController, node},
};
use serde_json::{Value, json};
use std::{error::Error, path::Path};

#[tokio::test]
async fn codex_credential_recording_replays_through_tokio_host() -> Result<(), Box<dyn Error>> {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/auth-node/codex-file.json"))?;
    let directory = std::env::temp_dir().join(format!("sdk-auth-parity-{}", std::process::id()));
    tokio::fs::create_dir(&directory).await?;
    let result = replay(&fixture, &directory.join("fixture.json")).await;
    tokio::fs::remove_dir_all(directory).await?;
    result
}

async fn replay(fixture: &Value, path: &Path) -> Result<(), Box<dyn Error>> {
    let host = TokioHost::new()?;
    let signal = AbortController::new().signal();
    let operation = async |verb, input| node::run(&host, verb, input, &signal).await;
    let key = json!({ "provider": "codex", "location": path });
    let request = json!({ "provider": "codex", "location": path, "expected": null, "value": fixture.get("value") });
    let initial = operation("auth.read", key.clone())
        .await
        .map_err(|error| error.to_string())?;
    assert_eq!(Some(&initial), fixture.get("initial"));
    let committed = operation("auth.commit", request.clone())
        .await
        .map_err(|error| error.to_string())?;
    assert_eq!(Some(&committed), fixture.get("written"));
    let result = operation("auth.read", key).await.map_err(|error| error.to_string())?;
    assert_eq!(Some(&result), fixture.get("read"));
    assert_eq!(
        Some(tokio::fs::read_to_string(path).await?.as_str()),
        fixture.get("encoded").and_then(Value::as_str)
    );
    let conflict = operation("auth.commit", request)
        .await
        .err()
        .ok_or("revision unexpectedly matched")?;
    for key in ["code", "message"] {
        assert_eq!(
            conflict.get(key),
            fixture.get("conflict").and_then(|fault| fault.get(key))
        );
    }
    Ok(())
}

#[test]
fn loopback_callback_policy_replays_typescript_responses() -> Result<(), Box<dyn Error>> {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/auth-node/loopback.json"))?;
    for case in cases {
        let input = json!({
            "provider": "codex",
            "port": 1455, "host": "127.0.0.1:1455", "state": "expected", "callbackPath": "/auth/callback",
            "method": case.get("method"), "fromBrowser": case.get("browser"),
        });
        let path = case.get("path").and_then(Value::as_str).ok_or("missing test path")?;
        let result = node::policy("auth.browser.request", &input, &mut |_, _| {
            let (path, state) = path
                .split_once("?state=")
                .map_or((path, None), |(path, state)| (path, Some(state)));
            Ok(json!({ "pathname": path, "states": state.into_iter().collect::<Vec<_>>() }))
        })
        .map_err(|error| error.to_string())?;
        assert_eq!(result.get("status"), case.get("status"));
        assert_eq!(result.get("page"), case.get("page"));
    }
    Ok(())
}

#[tokio::test]
async fn http2_peer_capacity_matches_the_recorded_reservations() -> Result<(), Box<dyn Error>> {
    use ai_agent_sdk::core::io::Host as _;

    let fixture: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/auth-node/http2-pool.json"))?;
    let remote = fixture.get("remote").cloned().ok_or("missing peer capacity")?;
    let host = TokioHost::new()?.with_callback("peerSettings", move |_, _| std::future::ready(Ok(remote.clone())));
    let signal = AbortController::new().signal();
    let remote = host.call("peerSettings", Value::Null, &signal).await?;
    let cap = node::policy(
        "auth.http2.capacity",
        &json!({"max": 100, "remote": remote}),
        &mut |_, _| Ok(Value::Null),
    )
    .map_err(|error| error.to_string())?;
    let maximum = cap
        .as_f64()
        .filter(|value| *value > 0.0)
        .ok_or("missing effective capacity")?;
    let mut active = fixture
        .get("requests")
        .and_then(Value::as_f64)
        .ok_or("missing request count")?;
    let mut counts = Vec::new();
    while active > maximum {
        counts.push(maximum);
        active -= maximum;
    }
    counts.push(active);
    counts.sort_by(f64::total_cmp);
    let recorded = fixture
        .get("counts")
        .and_then(Value::as_array)
        .ok_or("missing reserved stream counts")?;
    assert_eq!(counts, recorded.iter().filter_map(Value::as_f64).collect::<Vec<_>>());
    Ok(())
}
