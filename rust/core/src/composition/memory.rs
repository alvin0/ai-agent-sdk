use crate::io::bridge::{PolicyEffect, PolicyResult, callback_error};
use crate::io::{AbortSignal, Host};
use serde_json::{Value, json};

pub async fn run(host: &impl Host, input: &Value, signal: &AbortSignal) -> PolicyResult {
    let commit = input.get("commit") == Some(&Value::Bool(true));
    let start = effect(host, signal, "begin", Value::Null).await?;
    if start == true {
        return failed(host, signal, input, commit).await;
    }
    let result = effect(host, signal, "invoke", Value::Null).await?;
    if result.get("failed") == Some(&Value::Bool(true)) {
        return failed(host, signal, input, commit).await;
    }
    let status = if commit {
        "committed"
    } else if result.get("revision").is_some_and(Value::is_null) {
        "not-found"
    } else {
        "loaded"
    };
    if effect(host, signal, "succeeded", json!(status)).await? == false {
        return failed(host, signal, input, commit).await;
    }
    Ok(json!({"status": status, "revision": result.get("revision")}))
}

async fn failed(host: &impl Host, signal: &AbortSignal, input: &Value, commit: bool) -> PolicyResult {
    let flags = effect(host, signal, "failureFacts", Value::Null).await?;
    let aborted = flags.get("caller") == Some(&Value::Bool(true));
    let [code, message] = failure(commit, &flags);
    let details = json!({"code": code, "message": message, "aborted": aborted});
    effect(host, signal, "failure", details.clone()).await?;
    if aborted || input.get("required") == Some(&Value::Bool(true)) {
        return Err(details);
    }
    Ok(json!({"status": "disabled", "error": details}))
}

fn failure(commit: bool, flags: &Value) -> [&'static str; 2] {
    if flags.get("operation") != Some(&Value::Bool(true)) {
        return if commit {
            ["MEMORY_COMMIT_FAILED", "Memory commit did not complete"]
        } else {
            ["MEMORY_LOAD_FAILED", "Memory load did not complete"]
        };
    }
    if commit && flags.get("dispatched") == Some(&Value::Bool(true)) {
        return [
            "MEMORY_COMMIT_OUTCOME_UNKNOWN",
            "Memory commit outcome is unknown after cancellation or deadline",
        ];
    }
    if flags.get("caller") == Some(&Value::Bool(true)) {
        return ["RUNTIME_OPERATION_ABORTED", "Memory operation was aborted"];
    }
    if commit {
        [
            "MEMORY_COMMIT_TIMEOUT",
            "Memory commit exceeded its deadline before dispatch",
        ]
    } else {
        ["MEMORY_LOAD_TIMEOUT", "Memory load exceeded its deadline"]
    }
}

async fn effect(host: &impl Host, signal: &AbortSignal, kind: &str, input: Value) -> PolicyResult {
    host.call("composition", json!([kind, input]), signal)
        .await
        .map_err(callback_error)
}

pub(super) fn resume(input: &Value) -> PolicyResult {
    let mismatch = || {
        json!({"code": "MEMORY_BINDING_MISMATCH",
        "message": "The supplied memory binding does not match the persisted session"})
    };
    let persisted = input.get("id");
    let binding = input.get("binding");
    if input.get("accessor") == Some(&Value::Bool(true)) {
        return Err(mismatch());
    }
    let Some(id) = persisted else {
        return if binding.is_none() {
            Ok(Value::Null)
        } else {
            Err(mismatch())
        };
    };
    if super::bounded_text(id, 256).is_none() {
        return Err(mismatch());
    }
    let Some(binding) = binding else {
        return Err(json!({"code": "MEMORY_BINDING_REQUIRED",
            "message": "The persisted memory binding must be supplied to resume this session"}));
    };
    if binding != id {
        return Err(mismatch());
    }
    Ok(Value::Null)
}

pub(super) fn revision(host: &mut PolicyEffect<'_>, input: &Value) -> PolicyResult {
    let fields = if input == "commit" {
        &["revision"][..]
    } else {
        &["revision", "snapshot"]
    };
    let keys = host("keys", Value::Null)?;
    let invalid = || crate::io::bridge::policy_fault("TypeError", "Invalid memory store result");
    if keys.as_array().is_none_or(|keys| {
        keys.iter()
            .any(|key| key.as_str().is_none_or(|key| !fields.contains(&key)))
    }) {
        return Err(invalid());
    }
    let revision = host("revision", Value::Null)?;
    if super::bounded_text(&revision, 1_024).is_none() {
        return Err(invalid());
    }
    Ok(revision)
}
