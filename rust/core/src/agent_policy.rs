use crate::io::bridge::{BridgeTask, SyncEffects, policy_fault};
use crate::{
    history::storage,
    io::bridge::policy::{self, Effect, Fault},
};
use serde_json::{Value, json};

pub fn task(operation: &str, input: &str, sync: SyncEffects) -> serde_json::Result<BridgeTask> {
    let input = crate::js_json_utf16::encode(input);
    let task = match operation {
        operation if operation.starts_with("loop") => crate::agent_loop::bindings::task(operation, &input, sync)?,
        "optimizerMilestones" => {
            let count = serde_json::from_str(&input)?;
            BridgeTask::new(sync, |host, _| async move {
                crate::memory::milestones::project(&host, count).await
            })
        }
        "optimizerObservations" => {
            let request = serde_json::from_str(&input)?;
            BridgeTask::new(sync, |host, signal| async move {
                crate::memory::optimizer::project(&host, request, &signal).await
            })
        }
        "ledgerEstimate" => {
            let config = serde_json::from_str(&input)?;
            BridgeTask::new(sync, |host, signal| async move {
                crate::accounting::estimator_policy::run(&host, config, &signal).await
            })
        }
        "skillCatalogLookup" => {
            let request = serde_json::from_str(&input)?;
            BridgeTask::new(sync, |host, signal| async move {
                crate::skill::catalog_operations::run(&host, request, &signal).await
            })
        }
        "skillDiscovery" => {
            let config = serde_json::from_str(&input)?;
            BridgeTask::new(sync, |host, signal| async move {
                crate::skill::discovery::run(&host, config, &signal).await
            })
        }
        "skillResource" => {
            let request = serde_json::from_str(&input)?;
            BridgeTask::new(sync, |host, signal| async move {
                crate::skill::resources::run(&host, request, &signal).await
            })
        }
        "toolEvidenceModel" | "toolEvidenceReduce" => {
            let input: Value = serde_json::from_str(&input)?;
            let operation = operation.to_owned();
            BridgeTask::new(sync, |host, signal| async move {
                crate::tool_output::reduction::run(&operation, &input, &host, &signal).await
            })
        }
        operation if operation.starts_with("turn") => crate::agent_loop::policy_task(operation, &input, sync)?,
        "compactorRun" | "compactorMaintain" | "compactionSummary" => compaction(operation, &input, sync)?,
        _ => BridgeTask::new(sync, |_, _| async {
            Err(policy_fault("TypeError", "Unknown Core agent task"))
        }),
    };
    Ok(task.with_js_utf16(true))
}

fn compaction(operation: &str, input: &str, sync: SyncEffects) -> serde_json::Result<BridgeTask> {
    Ok(match operation {
        "compactorRun" => {
            let options = serde_json::from_str(input)?;
            BridgeTask::new(sync, |host, _| async move {
                crate::memory::compactor::compact(&host, options).await
            })
        }
        "compactorMaintain" => {
            let options = serde_json::from_str(input)?;
            BridgeTask::new(sync, |host, signal| async move {
                crate::memory::compactor::maintain(&host, options, &signal).await
            })
        }
        _ => {
            let options = serde_json::from_str(input)?;
            BridgeTask::new(sync, |host, signal| async move {
                crate::memory::summarizer::run(&host, options, &signal).await
            })
        }
    })
}

pub fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "historyLimits" | "historyRestore" | "historyCapacity" | "historyTimestamp" => {
            storage::dispatch(operation, input, host)
        }
        "ledgerLimits" | "ledgerLimitMessage" | "ledgerCapture" | "ledgerFinalize" => {
            crate::accounting::ledger::dispatch(operation, input, host)
        }
        "ledgerInit" | "ledgerStart" | "ledgerEnd" | "ledgerModel" | "ledgerAcceptModel" | "ledgerCharge"
        | "ledgerDefect" => crate::accounting::transactions::dispatch(operation, input, host),
        "ledgerUsagePolicy"
        | "ledgerDeliveryMode"
        | "ledgerReceipt"
        | "ledgerDeliveryMerge"
        | "ledgerDeliverySummary" => crate::accounting::delivery::dispatch(operation, input, host),
        "usageAggregate" | "usageBudgetTotal" | "usageCountersMissing" | "usageAuthoritative" => {
            crate::accounting::usage::dispatch(operation, input, host)
        }
        name if name.starts_with("session") => crate::agent_definition::policy(operation, input, host),
        _ => extended(operation, input, host),
    }
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn extended(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "historyCountImages" | "historyRetainEventImages" | "historyImageBatchCount" | "imagePlaceholder" => {
            crate::history::image_projection::dispatch(operation, input, host)
        }
        "optimizerConfig" | "optimizerBegin" | "optimizerMilestone" | "optimizerTargets" | "optimizerBalanced" => {
            crate::memory::optimizer_policy::dispatch(operation, input, host)
        }
        "memoryRecord"
        | "memoryRestore"
        | "memorySnapshotAdmission"
        | "memoryForget"
        | "memorySeedValidate"
        | "memoryCaptureObjective"
        | "memoryRewriteObjective" => crate::memory::records::dispatch(operation, input, host),
        "historyAppend" | "historyLoadSnapshot" => crate::history::transactions::dispatch(operation, input, host),
        "evidenceLines" | "evidenceLimits" | "evidenceVerify" => {
            crate::tool_output::reduction::dispatch(operation, input, host)
        }
        "toolJsonWrite" => crate::tool_output::write_guard::check(input, host),
        operation if operation.starts_with("loop") => crate::agent_loop::bindings::dispatch(operation, input, host),
        operation if operation.starts_with("turn") => crate::agent_loop::policy(operation, input, host),
        operation if operation.starts_with("mode") => crate::mode::dispatch(operation, input, host),
        "historyContent" => crate::history::content::dispatch(input, host),
        "historyContentBatch" => crate::history::content::batch(input),
        "historyTextBatch" => crate::history::content::text_batch(input),
        "historyPrune" => crate::history::storage::prune(input, host),
        "historyPairing" => crate::history::pairing::normalize(host),
        "historyProject" => history_project(input),
        operation if operation.starts_with("team") => crate::team::dispatch(operation, input, host),
        _ => crate::agent_definition::policy(operation, input, host),
    }
}

fn history_project(input: &Value) -> Result<Value, Fault> {
    let rows: Vec<crate::history::replay::ReplayRow> =
        serde_json::from_value(input.clone()).map_err(|error| Fault::new("TypeError", error.to_string()))?;
    Ok(json!(crate::history::replay::project(&rows)))
}

pub fn binding(
    operation: &str,
    input: &str,
    effect: impl FnMut(&str, String) -> Result<String, String>,
) -> serde_json::Result<String> {
    policy::binding(input, |value, host| dispatch(operation, value, host), effect)
}
