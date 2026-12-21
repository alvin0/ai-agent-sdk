use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

/// Choose a continuation only after all work observed at the join boundary drains.
pub fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        op if op.starts_with("teamPort") => super::host_ports::dispatch(op, input),
        "teamHookLaunch" => super::host_receipts::launch(input, host),
        "teamParked" => super::host_receipts::parked(input),
        "teamDriveBusy" => Err(Fault::new("Error", "Team member already has an active run")),
        "teamManagedBatchReserve" => super::managed_batch::reserve(input, host),
        "teamManagedBatchSettlement" => Ok(super::managed_batch::settlement(input)),
        "teamManagedBatchView" => Ok(super::managed_batch::view(input)),
        "teamManagedDependencies" => super::managed_scheduling::dependencies(input, host),
        "teamManagedScopes" => super::managed_scheduling::scopes(input, host),
        "teamManagedWorking" => super::managed_scheduling::working(host),
        "teamManagedCollaborationInstructions" => Ok(super::managed_collaboration::instructions(input)),
        "teamManagedCollaborationDeadline" => super::managed_collaboration::deadline(input),
        "teamManagedResolveSpawn" => super::managed_spawn::resolve(host),
        "teamManagedCanSpawn" => super::managed_spawn::available(input, host),
        "teamManagedNextName" => super::managed_spawn::next_name(host),
        "teamManagedHeld" => super::managed_spawn::held(host),
        "teamManagedAccess" => Ok(super::managed_spawn::team_access(input)),
        "teamManagedRole" => super::managed_spawn::role(input, host),
        "teamManagedWorkerInstructions" => Ok(super::managed_spawn::worker_instructions(input)),
        "teamManagedSettlementReport" => Ok(super::managed_settlements::report(input)),
        "teamManagedSettlementEvent" => super::managed_settlements::event(input, host),
        "teamManagedStartWorker" => super::worker::start_worker(host),
        "teamManagedWorkerFailureStatus" => super::worker::failure_status(host),
        "teamDisposalFailure" => super::lifecycle::disposal_failure(input, host),
        "teamBeginWorker" => super::lifecycle::begin_worker(host),
        "teamValidate" => super::validation::validate(input),
        "teamBoardTools" => Ok(super::board_tools::schemas(input == true)),
        "teamBoardToolParse" => super::board_tools::parse(input, host),
        "teamResultPageParse" => super::result_page::parse(host),
        "teamResultPage" => super::result_page::project(input),
        "teamCompose" => super::composed::connect(host),
        "teamComposedMemberMissing" => Err(super::composed::unknown_member(input)),
        "teamArguments" => super::arguments::parse(input, host),
        "teamMessageContent" => super::arguments::content(input, host),
        "teamMessageSchema" => Ok(super::arguments::message_schema(input)),
        "teamWorkerPrompt" => Ok(super::prompt::worker(input)),
        "teamWorkerDepth" => super::prompt::depth(input),
        "teamDrainQueue" => super::worker::drain_queue(host),
        "teamWorkerFailure" => super::worker::failure(input, host),
        "teamWorkerRejected" => super::worker::rejected(host),
        "teamWorkerDeadline" => super::worker::deadline(host),
        "teamProgressReport" => super::lifecycle::progress_report(host),
        "teamDelivery" => super::delegation::delivery(input, host),
        "teamJoinStep" => join_step(input, host),
        "teamJoinAfterDrain" => join_after_drain(host),
        "teamSettlementWake" => settlement_wake(host),
        "teamSettlementEvent" => Ok(settlement_event(input)),
        "teamWaitBudget" => wait_budget(input, host),
        "teamWaitOutcome" => Ok(wait_outcome(input)),
        "teamBatchAdmission" => batch_admission(input, host),
        "teamProgressHint" => super::progress::path_hint(host),
        "teamRemoteAdmit" => Ok(json!(
            integer(input.get("pending").unwrap_or(&Value::Null))?
                < integer(input.get("limit").unwrap_or(&Value::Null))?
        )),
        "teamEvictWorkers" => evict_workers(input, host),
        _ => Err(Fault::new("TypeError", "Unknown team policy operation")),
    }
}

fn fact(host: &mut Effect<'_>, name: &str) -> Result<bool, Fault> {
    Ok(host(name, Value::Null)?.as_bool().unwrap_or(false))
}

fn join_step(step: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let next = match step.as_str() {
        Some("prepare") => {
            if fact(host, "synthesis")? {
                "collaboration"
            } else {
                "members"
            }
        }
        Some("collaboration") => "members",
        Some("members") => "closing",
        Some("closing") => "idleBeforeFlush",
        Some("idleBeforeFlush") => "flush",
        Some("flush") => "idleAfterFlush",
        Some("idleAfterFlush") => "decide",
        Some("decide") => "prepare",
        _ => return Err(Fault::new("TypeError", "Unknown team join step")),
    };
    Ok(json!(next))
}

fn join_after_drain(host: &mut Effect<'_>) -> Result<Value, Fault> {
    if fact(host, "preparing")? || fact(host, "inputs")? || fact(host, "workers")? || fact(host, "reports")? {
        return Ok(json!("continue"));
    }
    if !fact(host, "synthesis")? {
        return Ok(json!("done"));
    }
    if fact(host, "exhausted")? {
        return Ok(json!("exhausted"));
    }
    Ok(json!("wake"))
}

fn settlement_wake(host: &mut Effect<'_>) -> Result<Value, Fault> {
    if fact(host, "aborted")? || fact(host, "running")? || fact(host, "disabled")? {
        return Ok(json!(false));
    }
    Ok(json!(fact(host, "leadDriven")? || fact(host, "joining")?))
}

fn settlement_event(input: &Value) -> Value {
    match input.as_str() {
        Some("member-run-start") => json!("start"),
        Some("member-run-end" | "member-run-error" | "member-run-cancelled") => json!("finish"),
        _ => Value::Null,
    }
}

fn wait_budget(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    if input.is_null() {
        return host("maximum", Value::Null);
    }
    let requested = integer(input)?;
    let minimum = integer(&host("minimum", Value::Null)?)?;
    let maximum = host("maximum", Value::Null)?;
    let budget = requested.max(minimum);
    Ok(json!(maximum.as_u64().map_or(budget, |max| budget.min(max))))
}

fn wait_outcome(input: &Value) -> Value {
    if input.get("steered").and_then(Value::as_bool) == Some(true) {
        return json!({ "interrupted": true, "timedOut": false, "settled": false });
    }
    let settled = input.get("settled").and_then(Value::as_bool) == Some(true);
    let bounded = input.get("bounded").and_then(Value::as_bool) == Some(true);
    json!({ "timedOut": !settled && bounded, "settled": settled })
}

pub(super) fn batch_admission(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let count = integer(input)?;
    let max = integer(&host("maxWorkers", Value::Null)?)?;
    let busy = integer(&host("busy", Value::Null)?)?;
    let free = max.saturating_sub(busy);
    let max_queued = integer(&host("maxQueued", Value::Null)?)?;
    let queued = integer(&host("queued", Value::Null)?)?;
    let can_admit = count.saturating_add(queued) <= free.saturating_add(max_queued);
    Ok(json!({ "free": free, "canAdmit": can_admit }))
}

fn evict_workers(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut excess = integer(input.get("size").unwrap_or(&Value::Null))?
        .saturating_sub(integer(input.get("limit").unwrap_or(&Value::Null))?);
    if excess == 0 {
        return Ok(Value::Null);
    }
    let count = integer(&host("snapshot", Value::Null)?)?;
    for index in 0..count {
        if host("remove", json!(index))?.as_bool() == Some(true) {
            excess -= 1;
            if excess == 0 {
                break;
            }
        }
    }
    Ok(Value::Null)
}

fn integer(value: &Value) -> Result<u64, Fault> {
    value
        .as_u64()
        .ok_or_else(|| Fault::new("TypeError", "Invalid team count"))
}
