//! Turn orchestration over application-owned model, tool, history, and event effects.

pub(crate) mod bindings;
pub mod config;
pub mod content;
pub mod dispatch;
pub mod effects;
pub mod event_queue;
mod events;
pub mod exhaustion;
pub mod final_outcome;
pub mod final_round;
pub mod hooks;
mod lifecycle_effects;
pub mod output;
pub(crate) mod preview;
pub mod program;
pub mod program_child;
pub mod program_constants;
pub mod request_limits;
pub use preview::summary as request_summary;
pub mod retry;
pub mod round;
pub(crate) mod run_errors;
pub mod schedule_policy;
pub mod slot;
pub mod stream;
pub mod terminal;
pub mod tool_result;
pub mod validation;

use crate::{
    execution::{TurnAction, TurnFeedback},
    host::{RunError, TurnExit, run_turn},
    io::{
        AbortSignal, Host, Value,
        bridge::{BridgeTask, SyncEffects, callback_error, policy_fault},
    },
};

async fn call(host: &impl Host, name: &str, value: Value, signal: &AbortSignal) -> Result<Value, Value> {
    host.call(name, value, signal).await.map_err(callback_error)
}

fn operation(action: TurnAction) -> &'static str {
    match action {
        TurnAction::RequestWorkRound => "requestWorkRound",
        TurnAction::DispatchTools => "dispatchTools",
        TurnAction::OpenFinalizeWindow => "openFinalizeWindow",
        TurnAction::BeforeCompletion => "beforeCompletion",
        TurnAction::EnsureTerminalAnswer => "ensureTerminalAnswer",
        TurnAction::AfterTurn => "afterTurn",
        TurnAction::RecheckTerminalAnswer => "recheckTerminalAnswer",
        TurnAction::Finish | TurnAction::Yield => "finish",
    }
}

async fn lifecycle(host: &impl Host, signal: &AbortSignal, bridge: bool) -> Result<(), Value> {
    let effects = effects::Effects {
        host,
        signal: signal.clone(),
    };
    let driver = lifecycle_effects::LifecycleEffects::default();
    call(host, "start", Value::Null, signal).await?;
    let exit = run_turn(async |action| {
        if bridge {
            return driver.feedback(action, &effects).await;
        }
        let feedback = call(host, operation(action), Value::Null, signal).await?;
        feedback
            .as_f64()
            .and_then(|code| TurnFeedback::try_from(code).ok())
            .ok_or_else(|| policy_fault("Error", format!("Invalid feedback for {}", operation(action))))
    })
    .await
    .map_err(|error| match error {
        RunError::Host(error) => error,
        RunError::Transition(error) => policy_fault("Error", error.to_string()),
    })?;
    call(host, "finish", Value::Bool(exit == TurnExit::Yielded), signal).await?;
    Ok(())
}

/// A run keeps one lifecycle task while the host streams model and tool events on demand.
/// Host exceptions may be opaque handles and are returned verbatim on terminal failure.
pub async fn run(host: &impl Host, signal: &AbortSignal) -> Result<(), Value> {
    drive(host, signal, false).await
}

async fn drive(host: &impl Host, signal: &AbortSignal, bridge: bool) -> Result<(), Value> {
    let mut result = lifecycle(host, signal, bridge).await;
    let cleanup = AbortSignal::default();
    if let Err(error) = result {
        result = call(host, "recover", error, &cleanup).await.map(|_| ());
        if let Err(error) = &result
            && let Err(report_error) = call(host, "report", error.clone(), &cleanup).await
        {
            result = Err(report_error);
        }
    }
    call(host, "close", Value::Null, &cleanup).await?;
    result
}

pub fn task(sync: SyncEffects) -> BridgeTask {
    BridgeTask::new(sync, |host, signal| async move {
        drive(&host, &signal, true).await.map(|()| Value::Null)
    })
}

pub fn policy(
    operation: &str,
    input: &Value,
    host: &mut crate::io::bridge::policy::Effect<'_>,
) -> Result<Value, crate::io::bridge::policy::Fault> {
    use serde_json::json;
    match operation {
        "turnDefaults" | "turnBounds" | "turnSnapshot" | "turnPositive" => {
            crate::agent_loop::config::dispatch(operation, input, host)
        }
        "turnDispatchPrepare" => crate::agent_loop::dispatch::prepare(input, host),
        "turnAssessExhaustion" => crate::agent_loop::exhaustion::assess(input, host),
        "turnFinalOutcome" => final_outcome::reason(input, host),
        "turnRecoveryText" => crate::agent_loop::terminal::recovery(input, host),
        "turnToolProgress" => crate::agent_loop::dispatch::progress(input, host),
        "turnHookTimeout" => crate::agent_loop::hooks::timeout(input).map(|value| json!(value)),
        operation if operation.starts_with("turnContent") => {
            crate::agent_loop::content::dispatch(operation, input, host)
        }
        "turnStreamValidate" => crate::agent_loop::validation::dispatch(input, host),
        "turnRoundProjection" => crate::agent_loop::round::project(input, host),
        "turnRequestSummary" => crate::agent_loop::request_summary(input, host),
        "turnRoundFinish" => Ok(crate::agent_loop::round::finish(input)),
        _ => Err(crate::io::bridge::policy::Fault::new(
            "TypeError",
            "Unknown turn policy",
        )),
    }
}

pub fn policy_task(operation: &str, input: &str, sync: SyncEffects) -> serde_json::Result<BridgeTask> {
    let input = crate::js_json_utf16::from_host(input)?;
    let operation = operation.to_owned();
    Ok(BridgeTask::new(sync, |host, signal| async move {
        match operation.as_str() {
            "turnHook" => hooks::run(&host, &input, &signal).await,
            "turnTerminalAnswer" => terminal::run(&host).await,
            _ => effects::run(&host, &operation, &input).await,
        }
    }))
}
