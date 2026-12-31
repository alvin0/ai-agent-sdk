//! Resolve live promise leases and validate a complete publication before
//! the first resolver runs. No callback or AbortSignal identity crosses.
use super::{Fault, Value, decode, json};
use serde::Deserialize;
use std::collections::BTreeSet;

use crate::team::drive::{Lease, UNAVAILABLE};

/// The options of a managed team. The host reads them by name, also from a prototype.
const MANAGED: &[&str] = &[
    "messageBoard",
    "memory",
    "lifecycleHooks",
    "registry",
    "lead",
    "leadName",
    "leadDescription",
    "team",
    "maxWorkers",
    "progressUpdates",
    "maxQueued",
    "modelToolSurface",
    "progressiveToolDisclosure",
    "maxPendingInputs",
    "collaboration",
    "delegationMode",
    "depth",
    "maxDepth",
    "inheritLeadTools",
    "leadOnlyTools",
    "autoLeadCoordination",
    "workerTeamTools",
    "requireWorkerText",
    "maxTaskBytes",
    "maxSpecialtyBytes",
    "defaultSpawnContext",
    "roles",
    "writeScopePolicy",
    "maxDependencyReportBytes",
    "maxRetainedWorkers",
    "workerTimeoutMs",
    "observerTimeoutMs",
    "closeTimeoutMs",
    "allowModelWorkerCancellation",
    "spawnTimeoutMs",
    "workerTemplate",
    "workerFactory",
    "leadSessionOptions",
    "workerSessionOptions",
    "workerSessionOptionsFactory",
    "onWorkerEvent",
];

pub(super) fn collision(input: &Value) -> Result<Value, Fault> {
    #[derive(Deserialize)]
    struct Collision<'a> {
        channel: &'a str,
        address: u32,
        pending: Vec<u32>,
    }
    let Collision {
        channel,
        address,
        pending,
    } = decode(input)?;
    let message = match channel {
        "member" => UNAVAILABLE,
        "setup" => "A worker setup receipt is already queued",
        _ => return Err(Fault::new("TypeError", "Unknown team queue")),
    };
    if !pending.contains(&address) {
        return Err(Fault::new("Error", "Unrelated team queue entries"));
    }
    Ok(json!({"reject":"incoming","message":message}))
}

pub(super) fn queues() -> Value {
    json!({
        "deadline":{"message":crate::run_engine::resident::WORKER_TIMEOUT_TEXT,
                    "name":"TimeoutError","code":crate::run_engine::resident::WORKER_TIMEOUT_CODE},
        "member":{"drain":true,"channel":"member"},
        "setup":{"drain":false,"channel":"setup"},
        "active":Lease::active(),
        "facade":{
            "invalid":"Invalid managed team configuration","command":"Unknown managed team command",
            "setup":"Missing worker setup capability","followup":"Missing worker follow-up capability",
            "worker":"Missing Rust team worker capability","closed":"Team member is closed",
            "cycle":crate::team::coordination::CYCLE,"cycleCode":"TEAM_WAIT_CYCLE",
            "memory":"Team memory is disabled",
            "observed":"Missing observed worker response","detached":"linked agent is no longer attached",
            "emptyInstructions":"","steered":crate::team::coordination::ACCEPTED,
            "end":"close","workerType":"worker","abort":"aborted",
            "stopProgress":"closed","steer":"steered"
        },
        "missing":{
            "resume":"Rust team resumed a member without host capability",
            "admit":"Rust team published a member without a host capability handler",
            "redirect":"Missing worker redirection capability",
            "spawn":"Invalid spawn fault",
            "cancel":"Missing team cancellation capability",
            "setup":"Missing team setup capability"
        },
        "redirect":"work redirected",
        "firstGeneration":0,
        "lead":0,
        "settleWait":true,
        "steering":"Team lead received steering",
        "memberHost":{
            "emptyNative":[], "overlay":false,
            "failure":{"cancelled":"reported","published":"reported","unpublished":"cause"},
            "delivery":{
                "direct":{"trace":false,"empty":{"op":"finish","value":null}},
                "observed":{"trace":true,"empty":{"op":"throw","key":"observed"}}
            }
        },
        "catalog":{"order":["application","controls"],"empty":[],"block":"text","emptyResult":null,
            "requestSources":["request","application"]},
        "absentDelivery":{},
        "teamOptions":super::delivery::names(),
        "managedOptions":MANAGED
    })
}

#[derive(Deserialize)]
struct Addresses {
    expected: Vec<u32>,
    received: Vec<u32>,
    setup: bool,
}

pub(super) fn check(input: &Value) -> Result<Value, Fault> {
    let Addresses {
        expected,
        received,
        setup,
    } = decode(input)?;
    let missing = expected.len() != received.len();
    let mut pending: BTreeSet<_> = expected.into_iter().collect();
    if missing || received.into_iter().any(|id| !pending.remove(&id)) {
        let message = match (setup, missing) {
            (true, _) => "Invalid Rust worker setup receipt batch",
            (_, true) => "Missing Rust team publication",
            _ => "Invalid Rust team publication address",
        };
        return Err(Fault::new("Error", message));
    }
    Ok(Value::Null)
}
