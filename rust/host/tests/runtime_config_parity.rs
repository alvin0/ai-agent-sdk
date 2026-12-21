use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, HostError},
        runtime::{adapter_failure_kind, close_adapter, dispatch_policy},
    },
};
use serde_json::{Value, json};
use std::{error::Error, io};

#[test]
fn replays_retry_configuration() -> Result<(), Box<dyn Error>> {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/runtime/retry-config.json"))?;
    for case in cases {
        let config = case.get("config");
        let input = json!({"path": "policy", "present": config.is_some()});
        let mut copied_codes = None;
        let result = dispatch_policy("retryConfig", &input, &mut |kind, fallback| {
            retry_effect(kind, &fallback, config, &mut copied_codes)
        });
        match result {
            Ok(actual) => compare_policy(actual, copied_codes, &case)?,
            Err(error) => assert_eq!(error.get("message"), case.get("error"), "{case}"),
        }
    }
    Ok(())
}

fn compare_policy(mut actual: Value, codes: Option<Value>, case: &Value) -> Result<(), io::Error> {
    let expected = case
        .get("result")
        .ok_or_else(|| io::Error::other("Missing retry result"))?;
    if let Some(codes) = codes
        && let Some(target) = actual.get_mut("retryableCodes")
    {
        *target = codes;
    }
    for key in ["initialDelayMs", "maxDelayMs", "jitterRatio"] {
        if let Some(number) = actual.get_mut(key)
            && let Some(recorded) = expected.get(key)
        {
            assert_eq!(number.as_f64(), recorded.as_f64(), "{case}");
            *number = recorded.clone();
        }
    }
    assert_eq!(&actual, expected, "{case}");
    Ok(())
}

fn retry_effect(
    kind: &str,
    fallback: &Value,
    config: Option<&Value>,
    copied: &mut Option<Value>,
) -> Result<Value, Value> {
    let backoff = config.and_then(|value| value.get("backoff"));
    let codes = config.and_then(|value| value.get("retryableCodes"));
    let read = |value: Option<&Value>, key: &str| {
        value
            .and_then(|value| value.get(key))
            .filter(|value| !value.is_null())
            .unwrap_or(fallback)
            .clone()
    };
    let keys = |value: Option<&Value>| {
        json!(
            value
                .and_then(Value::as_object)
                .into_iter()
                .flat_map(|object| object.keys())
                .collect::<Vec<_>>()
        )
    };
    let values = || codes.and_then(Value::as_array).into_iter().flatten();
    Ok(match kind {
        "mode" | "maxRetries" => read(config, kind),
        "keys" => keys(config),
        "backoffKeys" => keys(backoff),
        "captureBackoff" => json!(backoff.is_some()),
        "captureCodes" => json!(codes.is_some()),
        "codesEmpty" => json!(values().count() == 0),
        "codesInvalid" => json!(values().any(|value| value.as_str().is_none_or(str::is_empty))),
        "codesDuplicate" => {
            let mut seen = std::collections::HashSet::new();
            json!(values().any(|value| !seen.insert(value)))
        }
        "copyCodes" => {
            *copied = codes.cloned();
            Value::Null
        }
        "initialDelayMs" | "maxDelayMs" | "jitterRatio" => read(backoff, kind),
        _ => return Err(json!({"message": format!("Unexpected retry effect {kind}")})),
    })
}

#[test]
fn replays_plugin_commit_and_rollback_order() -> Result<(), Box<dyn Error>> {
    let cases: Vec<Value> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/runtime/plugins.json"))?;
    for case in cases {
        let kind = case.get("kind").and_then(Value::as_str).unwrap_or_default();
        let mut outer = Vec::new();
        let installed = dispatch_policy("installPlugin", &Value::Null, &mut |effect, _| {
            let seen = match effect {
                "setup" => Some("setup"),
                "prepare" => Some("prepare"),
                "notify" => Some("updated"),
                "rollback" => Some("cleanup"),
                _ => None,
            };
            outer.extend(seen);
            if matches!(
                (effect, kind),
                ("setup", "duplicate") | ("prepare", "invalid-commit") | ("rollback", _)
            ) {
                Err(json!({"handle": 1}))
            } else {
                Ok(Value::Null)
            }
        });
        if installed.is_ok() {
            replay_uninstall(&mut outer, kind);
        }
        let trace = case
            .get("trace")
            .and_then(Value::as_array)
            .ok_or_else(|| io::Error::other("Missing plugin trace"))?;
        let expected = trace
            .iter()
            .filter_map(|row| row.get(0).and_then(Value::as_str))
            .filter(|effect| matches!(*effect, "setup" | "prepare" | "updated" | "cleanup"))
            .collect::<Vec<_>>();
        let mut compressed = Vec::new();
        for effect in expected {
            if effect != "prepare" || compressed.last() != Some(&effect) {
                compressed.push(effect);
            }
        }
        if kind == "duplicate" {
            assert_eq!(outer, ["setup"]);
        } else {
            assert_eq!(outer, compressed, "{case}");
        }
    }
    Ok(())
}

fn replay_uninstall(trace: &mut Vec<&str>, kind: &str) {
    let result = dispatch_policy("uninstallPlugin", &Value::Null, &mut |effect, _| match effect {
        "notify" => {
            trace.push("updated");
            Ok(Value::Null)
        }
        "cleanup" => {
            trace.push("cleanup");
            if kind == "cleanup-failure" {
                Err(json!({"handle": 1}))
            } else {
                Ok(Value::Null)
            }
        }
        _ => Ok(Value::Null),
    });
    assert_eq!(result.is_err(), kind == "cleanup-failure");
}

#[tokio::test]
async fn replays_raw_adapter_failure_and_close_outcomes() -> Result<(), Box<dyn Error>> {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/runtime/raw-adapter.json"))?;
    for case in cases {
        let mode = case.get("mode").and_then(Value::as_str).unwrap_or_default();
        let trace = case
            .get("trace")
            .and_then(Value::as_array)
            .ok_or_else(|| io::Error::other("Missing adapter trace"))?;
        if mode.starts_with("next-") {
            let reason = trace
                .get(1)
                .and_then(|chunk| chunk.get("reason"))
                .ok_or_else(|| io::Error::other("Missing reason"))?;
            let code = reason
                .get("failure")
                .and_then(|failure| failure.get("code"))
                .and_then(Value::as_str)
                .ok_or_else(|| io::Error::other("Missing failure code"))?;
            assert_eq!(
                Some(adapter_failure_kind(false, code)),
                reason.get("kind").and_then(Value::as_str)
            );
        } else if mode.starts_with("return") {
            let host = close_host(mode)?;
            let closed = close_adapter(&host, &AbortSignal::default(), 5).await?;
            assert_eq!(closed, trace.last().and_then(|event| event.get("code")).is_none());
        }
    }
    Ok(())
}

fn close_host(mode: &str) -> Result<TokioHost, HostError> {
    let timeout = mode == "return-timeout";
    let rejected = mode == "return-rejects";
    Ok(TokioHost::new()?.with_callback("close", async move |_, _| {
        if timeout {
            std::future::pending::<()>().await;
        }
        if rejected {
            return Err(HostError::Other("close rejected".into()));
        }
        Ok(Value::Null)
    }))
}
