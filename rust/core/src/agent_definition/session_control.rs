use super::call;
use crate::io::{
    AbortSignal, Host,
    bridge::policy::{Effect, Fault},
};
use crate::run_engine::agent::options::creation::{MemorySource, missing_broker, require_broker};
use serde_json::{Value, json};

pub fn policy(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "sessionPrepareCompact" => prepare_compact(input, host),
        "sessionConstruct" => construct(host),
        "sessionResume" => sequence(
            host,
            &["validate", "conversation", "history", "memory", "create", "activations"],
        ),
        "sessionSnapshotCapture" => snapshot(host),
        "sessionStream" => sequence(host, &["assertOpen", "stream"]),
        "sessionCatalogLookup" => catalog(host),
        _ => Err(Fault::new("TypeError", "Unknown session control operation")),
    }
}

fn sequence(host: &mut Effect<'_>, effects: &[&str]) -> Result<Value, Fault> {
    let mut result = Value::Null;
    for effect in effects {
        result = host(effect, Value::Null)?;
    }
    Ok(result)
}

fn construct(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mode = host("mode", Value::Null)?;
    if require_broker(mode.as_str().unwrap_or_default()) && !sync_flag(host, "hasBroker")? {
        let id = host("agentId", Value::Null)?;
        return Err(missing_broker(id.as_str().unwrap_or_default()));
    }
    sequence(host, &["definition", "normalize", "limits", "sections", "conversation"])?;
    let history = if sync_flag(host, "existingHistory")? {
        "useHistory"
    } else {
        "newHistory"
    };
    host(history, Value::Null)?;
    if sync_flag(host, "hasImagePolicy")? {
        host("configureImages", Value::Null)?;
    }
    sequence(host, &["skills", "catalog", "codeMode", "lifecycle", "validateGrants"])?;
    if sync_flag(host, "namedToolChoice")? {
        host("validateChoice", Value::Null)?;
    }
    let kind = host("memoryKind", Value::Null)?;
    let memory = match MemorySource::select(kind == "instance", kind == "snapshot") {
        MemorySource::Instance => "useMemory",
        MemorySource::Snapshot => "resumeMemory",
        MemorySource::New => "newMemory",
    };
    host(memory, Value::Null)?;
    sequence(host, &["captureObjective", "compactor", "bind"])?;
    if sync_flag(host, "hasTeam")? {
        host("attach", Value::Null)?;
    }
    Ok(Value::Null)
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn snapshot(host: &mut Effect<'_>) -> Result<Value, Fault> {
    sequence(
        host,
        &["activations", "captureHistory", "binding", "identity", "captureMemory"],
    )?;
    let mut fields = vec!["version", "conversationId", "agentId", "history", "memory"];
    if sync_flag(host, "hasBinding")? {
        fields.push("memoryBindingId");
    }
    if sync_flag(host, "hasActivations")? {
        fields.push("skills");
    }
    host("object", json!(fields))
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn catalog(host: &mut Effect<'_>) -> Result<Value, Fault> {
    if crate::run_engine::agent::options::creation::project_team_catalog(sync_flag(host, "hasCatalog")?, || {
        sync_flag(host, "hasFilter")
    })? {
        return host("filterCatalog", Value::Null);
    }
    host("catalog", Value::Null)
}

fn sync_flag(host: &mut Effect<'_>, effect: &str) -> Result<bool, Fault> {
    Ok(host(effect, Value::Null)? == Value::Bool(true))
}

pub async fn run(host: &impl Host, signal: &AbortSignal, input: &Value) -> Result<Value, Value> {
    match input.get("operation").and_then(Value::as_str) {
        Some("sessionRunPublic") => {
            call(host, signal, "consume", Value::Null).await?;
            call(host, signal, "result", Value::Null).await
        }
        _ => compact(host, signal, input).await,
    }
}

async fn compact(host: &impl Host, signal: &AbortSignal, input: &Value) -> Result<Value, Value> {
    let runtime = input.get("runtime") == Some(&Value::Bool(true));
    let result = if runtime {
        call(host, signal, "compactRuntime", Value::Null).await
    } else {
        async {
            call(host, signal, "prepare", Value::Null).await?;
            call(host, signal, "compact", Value::Null).await
        }
        .await
    };
    call(host, signal, "release", Value::Null).await?;
    result
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn prepare_compact(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let runtime = input.get("runtime") == Some(&Value::Bool(true));
    if runtime {
        host("ledger", Value::Null)?;
    }
    host("activate", Value::Null)?;
    if sync_flag(host, "hasHooks")? {
        host("scope", Value::Null)?;
    }
    if runtime {
        host("bindAccounting", Value::Null)?;
    }
    Ok(Value::Null)
}
