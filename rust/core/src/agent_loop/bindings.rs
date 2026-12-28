use crate::io::bridge::{
    BridgeTask, SyncEffects,
    policy::{Effect, Fault},
    policy_fault,
};
use serde_json::Value;

pub fn task(operation: &str, input: &str, sync: SyncEffects) -> serde_json::Result<BridgeTask> {
    Ok(match operation {
        "loopProgramChild" => {
            let config = crate::js_json_utf16::from_host(input)?;
            BridgeTask::new(sync, move |host, signal| async move {
                super::program_child::run(&host, &config, &signal).await
            })
        }
        "loopOutput" => {
            let config = crate::js_json_utf16::from_host(input)?;
            BridgeTask::new(sync, move |host, signal| async move {
                super::output::bound(&host, &config, &signal).await
            })
        }
        "loopSlot" => super::slot::task(input, sync)?,
        "loopRetryWait" => {
            let config = crate::js_json_utf16::from_host(input)?;
            BridgeTask::new(sync, move |host, signal| async move {
                super::retry::wait(&host, &config, &signal).await
            })
        }
        _ => BridgeTask::new(sync, |_, _| async {
            Err(policy_fault("TypeError", "Unknown agent loop task"))
        }),
    })
}

pub fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "loopToolStartEvent" => Ok(super::events::tool_start(input)),
        "loopToolResultEvent" => Ok(super::events::tool_result(input)),
        "loopToolEndEvent" => Ok(super::events::tool_end(input)),
        "loopToolResultSnapshot" => super::tool_result::snapshot(input, host),
        "loopToolErrorCode" => Ok(super::tool_result::error_code(host)),
        "loopToolErrorMessage" => Ok(super::tool_result::error_message(host)),
        "loopToolTeardown" => Ok(super::tool_result::teardown(input)),
        "loopToolCheckpoint" => Ok(super::tool_result::checkpoint(input)),
        "loopProgramCapture" => super::program::capture(input, host),
        "loopProgramLoaded" => Ok(super::program::loaded(input)),
        "loopProgramSchema" => super::program::schema(input, host),
        "loopScheduleSettings" => super::schedule_policy::settings(host),
        "loopCallIdentity" => super::schedule_policy::call_identity(host),
        "loopRetryCap" => super::retry::cap(input, host),
        "loopRetryDelay" => super::retry::delay(input, host),
        _ => Err(Fault::new("TypeError", "Unknown agent loop operation")),
    }
}
