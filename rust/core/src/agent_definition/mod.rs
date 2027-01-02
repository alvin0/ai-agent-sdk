pub(crate) mod capabilities;
mod context;
pub mod context_constants;
pub(crate) mod definition;
mod hook_lifecycle;
pub mod inherit;
pub(crate) mod section;
pub(crate) use hook_lifecycle::activation;
mod hook_steps;
mod hooks;
pub mod instruction_constants;
mod run_options;
mod session_compaction;
mod session_control;
pub(crate) mod session_effects;
mod session_init;
mod session_memory;
pub(crate) mod session_options;
mod session_publication;
pub(crate) mod session_run;
mod session_skills;
mod session_state;
pub(crate) use session_state::busy_message;
mod trace;

use crate::io::{
    AbortSignal, Host,
    bridge::{
        BridgeTask, SyncEffects, callback_error,
        policy::{Effect, Fault},
    },
};
use serde_json::{Value, json};

pub fn policy(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "sessionConstruct"
        | "sessionResume"
        | "sessionSnapshotCapture"
        | "sessionStream"
        | "sessionCatalogLookup"
        | "sessionPrepareCompact" => session_control::policy(operation, input, host),
        "sessionContext" | "sessionSkills" | "sessionCatalog" | "sessionTeamAttachment" | "sessionCodeMode" => {
            session_init::policy(operation, host)
        }
        "contextDefine" | "contextCapture" => context::capture(operation, input, host),
        "sessionCaptureSkills" => session_skills::capture(input, host),
        "sessionObjective" => session_memory::objective(input, host),
        "sessionPublication" => session_publication::capture(input, host),
        "sessionRunOptions" => run_options::plan(host),
        "sessionPublicationStatus" | "sessionRunOutcome" => session_run::policy(operation, input, host),
        "sessionLease" | "sessionAdmit" | "sessionReset" | "sessionRelease" => {
            session_state::policy(operation, input, host)
        }
        "sessionAppendInput"
        | "sessionBeginLifecycle"
        | "sessionInputMessage"
        | "sessionInject"
        | "sessionInputBoundary"
        | "sessionRuntimeBinding"
        | "sessionInstruction"
        | "sessionCompactionConfig"
        | "sessionTraceAccount" => session_effects::policy(operation, input, host),
        name if name.starts_with("session") => session_options::policy(name, input, host),
        _ => authoring(operation, input, host),
    }
}

// Preserve lazy compilation of authoring, hooks and trace projection on
// the first session. Context capture is part of session construction.
#[cfg_attr(target_arch = "wasm32", inline(never))]
fn authoring(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "traceTree" => trace::build(host),
        "hookPendingPrompts" | "hookPromptRewrite" | "hookToolBefore" | "hookToolAfter" | "hookContinuation"
        | "hookNotifications" => hook_steps::policy(operation, input, host),
        name if name.starts_with("hookLifecycle") => hook_lifecycle::policy(name, input, host),
        name if name.starts_with("hook") => hooks::policy(name, input, host),
        _ => definition::dispatch(operation, input, host),
    }
}

pub async fn run(host: &impl Host, signal: &AbortSignal, input: Value) -> Result<Value, Value> {
    match input.get("operation").and_then(Value::as_str) {
        Some("contextReconcile") => context::reconcile(host, signal, &input).await,
        Some("sessionRunPublic" | "sessionCompactPublic") => session_control::run(host, signal, &input).await,
        Some(name) if name.starts_with("sessionHook") => session_effects::run(host, signal, &input).await,
        Some("sessionCompact") => session_compaction::run(host, signal).await,
        Some("sessionPrepareSkills") => session_skills::prepare(host, signal, &input).await,
        Some("sessionMemory") => session_memory::persist(host, signal, &input).await,
        Some("sessionRun") => session_run::run(host, signal).await,
        _ => run_hook(host, signal, &input).await,
    }
}

async fn run_hook(host: &impl Host, signal: &AbortSignal, input: &Value) -> Result<Value, Value> {
    match input.get("operation").and_then(Value::as_str) {
        Some(name) if name.starts_with("hookLifecycle") => hook_lifecycle::run(host, signal, input).await,
        Some(name) if name.starts_with("hookAdapter") => hook_steps::run(host, signal, input).await,
        Some("hookStep") => hook_steps::step(host, signal).await,
        Some("hookFlush") => hooks::flush(host, signal).await,
        Some("hookFire") => hooks::run(host, signal, input).await,
        _ => Err(json!({"message": "Unknown Core agent task operation"})),
    }
}

pub fn task(input: &str, sync: SyncEffects) -> serde_json::Result<BridgeTask> {
    let input = serde_json::from_str(&crate::js_json_utf16::encode(input))?;
    Ok(BridgeTask::new(sync, |host, signal| async move { run(&host, &signal, input).await }).with_js_utf16(true))
}

async fn call(host: &impl Host, signal: &AbortSignal, name: &str, payload: Value) -> Result<Value, Value> {
    host.call(name, payload, signal).await.map_err(callback_error)
}
