mod action_fusion;
mod agent_helpers;
mod answer;
mod approval;
mod budget_reminders;
mod code_mode;
mod finalize_window;
mod instances;
mod loop_schedule;
mod loop_tools;
mod managed_batch_host;
mod managed_close;
mod managed_collaboration;
mod managed_controls;
mod managed_join;
mod managed_lazy;
mod managed_lead;
mod managed_options;
mod managed_scheduling;
mod managed_settlements;
mod managed_worker;
mod mode_completion;
mod mode_hooks;
mod mode_marker;
mod model_round_request;
mod model_round_result;
mod nested_grant;
mod output_schema_tree;
mod program_exposure;
mod program_grant;
mod program_results;
mod progress;
mod repeat_recovery;
mod request_retry;
mod round_decision;
mod session_support;
mod spill_read;
mod spill_store;
mod stream_validation;
mod team_capabilities;
mod team_control_plane;
mod team_delivery;
mod team_helpers;
mod team_input;
mod team_internals;
mod team_mailbox;
mod team_model_surface;
mod team_observation;
mod team_progress;
mod team_remote;
mod team_result_tools;
mod team_results;
mod team_roster;
mod team_support;
pub(super) use team_support::{record_wake, response_failure};
mod team_tools;
mod team_wait;
mod team_wake;
mod team_wake_state;
mod team_work;
mod team_worker_session;
mod team_write_scopes;
mod terminal_answer;
mod tool_call_host;
mod tool_definition;
mod tool_errors;
mod tool_execution;
mod tool_pipeline;
mod tool_registry;
mod tool_result_host;
mod tool_stages;
mod turn_config;
mod turn_content;
mod turn_state;
mod turn_support;
mod user_input;
mod user_input_tool;
mod work_step;

use super::{Js, JsResult, Type};

pub fn agent_bridge<J: Js>(js: J, method: &str, args: J::Value, hooks: J::Value) -> JsResult<J> {
    match method {
        "sessionSupport" => session_support::dispatch(js, &args, hooks),
        _ => general_bridge(js, method, args, hooks),
    }
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn general_bridge<J: Js>(js: J, method: &str, args: J::Value, hooks: J::Value) -> JsResult<J> {
    match method {
        "answerHandler" | "answerCut" | "answerRestore" => answer::dispatch(js, method, &args, hooks),
        "progress" => progress::process(js, js.get(&args, "0")?, js.get(&args, "1")?, &hooks),
        "modeCompletion" => mode_completion::dispatch(js, &args, hooks),
        "modeMarker" => mode_marker::dispatch(js, &args, &hooks),
        "deepHooks" | "checkPrompt" | "orphanPrompt" => mode_hooks::dispatch(js, method, &args, hooks),
        "agentHelpers" => agent_helpers::dispatch(js, args, hooks),
        method if method.starts_with("managed") || method.starts_with("team") => team_bridge(js, method, args, hooks),
        "approveToolCall" => tool_pipeline::approve_call(js, &args, hooks),
        "toolExecution" => tool_execution::create(js, &js.get(&args, "0")?, hooks),
        "toolPipelineSupport" => tool_pipeline::support(js, &args, hooks),
        "toolApprovalEvents" => tool_call_host::approval_events(js, &args, hooks),
        "toolStages" => tool_stages::dispatch(js, &args, hooks),
        "toolResultHost" => tool_result_host::dispatch(js, &args, hooks),
        "toolCallRace" => tool_pipeline::race_async(js, js.get(&args, "0")?, js.get(&args, "1")?, true),
        "toolPipeline" => tool_pipeline::dispatch(js, args, hooks),
        "loopSchedule" => loop_schedule::dispatch(js, &args, hooks),
        "scheduledSlot" => instances::slot(js, &args, hooks),
        "programGrant" => program_grant::dispatch(js, &args, &hooks),
        "programExposure" => program_exposure::dispatch(js, &args, hooks),
        "readSpillTool" => spill_read::create(js, &args, &hooks),
        "memorySpillStore" => spill_store::create(js, &js.get(&args, "0")?, hooks),
        "programResults" => program_results::dispatch(js, &args, &hooks),
        "programRun" => instances::program(js, &args, hooks),
        "modelRoundStream" => loop_tools::stream_round(js, &args, hooks),
        "toolRender" | "toolExecutionMode" | "toolCapture" | "toolCaptureList" => {
            tool_definition::dispatch(js, method, &args, hooks)
        }
        "actionFusion" => action_fusion::create(js, &js.get(&args, "0")?, hooks),
        "codeMode" => code_mode::dispatch(js, &args, &hooks),
        "outputSchemaTree" => output_schema_tree::dispatch(js, &args, &hooks),
        "nestedGrant" => nested_grant::dispatch(js, &args, &hooks),
        "toolRegistry" => tool_registry::dispatch(js, &args, hooks),
        "toolApproval" => approval::dispatch(js, &args, hooks),
        "toolErrorCode" | "toolErrorRendering" | "renderToolError" | "toolErrorDisposition" | "publicToolException" => {
            tool_errors::dispatch(js, method, &args, &hooks)
        }
        _ => turn_bridge(js, method, args, hooks),
    }
}

fn team_bridge<J: Js>(js: J, method: &str, args: J::Value, hooks: J::Value) -> JsResult<J> {
    match method {
        "managedBatchHost" => managed_batch_host::run(js, args, hooks),
        "managedWorker" => managed_worker::dispatch(js, args, hooks),
        "managedCollaboration" => managed_collaboration::dispatch(js, args, hooks),
        "managedClose" => managed_close::run(js, args, hooks),
        "managedControls" => managed_controls::dispatch(js, args, hooks),
        "managedLead" => managed_lead::hooks(js, args),
        "managedLazy" => managed_lazy::dispatch(js, args, hooks),
        "managedJoin" => managed_join::run(js, args, hooks),
        "managedOptions" => managed_options::dispatch(js, args, hooks),
        "managedScheduling" => managed_scheduling::dispatch(js, args, hooks),
        "managedSettlements" => managed_settlements::dispatch(js, args, hooks),
        "teamProgress" => team_progress::connect(js, js.get(&args, "0")?, js.get(&args, "1")?, hooks),
        "teamProgressChannel" => team_progress::channel::dispatch(js, args, hooks),
        "teamModelSurface" => team_model_surface::connect(js, js.get(&args, "0")?, hooks),
        "teamObservation" => team_observation::connect(js, args, hooks),
        "teamInternals" => team_internals::dispatch(js, args, hooks),
        "teamDelivery" => team_delivery::dispatch(js, args, hooks),
        "teamInput" => team_input::open(js, js.get(&args, "0")?, hooks),
        "teamMailbox" => team_mailbox::dispatch(js, args, hooks),
        "teamCapabilities" => team_capabilities::dispatch(js, args, hooks),
        "teamControlPlane" => team_control_plane::dispatch(js, args, hooks),
        "teamRemote" => team_remote::send(js, args, hooks),
        "teamResultTools" => team_result_tools::dispatch(js, args, hooks),
        "teamResults" => team_results::dispatch(js, args, hooks),
        "teamRoster" => team_roster::create(js, args, hooks),
        "teamTools" => team_tools::connect(js, args, hooks),
        "teamWait" => team_wait::run(js, args, hooks),
        "teamWake" => team_wake::run(js, args, hooks),
        "teamWriteScopes" => team_write_scopes::dispatch(js, args, hooks),
        "teamWork" => team_work::dispatch(js, args, hooks),
        "teamWorkerSession" => team_worker_session::dispatch(js, args, hooks),
        "teamSupport" => team_support::dispatch(js, args, hooks),
        "teamHelpers" => team_helpers::dispatch(js, args, hooks),
        _ => Err(js.error("TypeError", "Unknown Core agent JavaScript bridge method")),
    }
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn turn_bridge<J: Js>(js: J, method: &str, args: J::Value, hooks: J::Value) -> JsResult<J> {
    match method {
        "repeatRecovery" => repeat_recovery::create(js, js.get(&args, "0")?, hooks),
        "openFinalizeWindow" => finalize_window::open(js, &js.get(&args, "0")?, &hooks),
        "turnBudgetReminder" => budget_reminders::turn(js, &js.get(&args, "0")?, &hooks),
        "toolBudgetReminder" => budget_reminders::tool(js, &js.get(&args, "0")?),
        "workRequestRetry" => request_retry::dispatch(js, &args, hooks),
        "workRoundDecision" => round_decision::dispatch(js, &args, hooks),
        "workStep" => work_step::dispatch(js, &args, hooks),
        "terminalAnswer" => terminal_answer::dispatch(js, &args, hooks),
        "turnConfig" => turn_config::dispatch(js, &args, &hooks),
        "turnState" => turn_state::create(js, &args, hooks),
        "turnSupport" => turn_support::dispatch(js, &args, hooks),
        "streamChunkValidator" => stream_validation::create(js, js.get(&args, "0")?),
        "turnContent" => turn_content::dispatch(js, &args, hooks),
        "userInputTool" => user_input_tool::create(js, &js.get(&args, "0")?, hooks),
        "userInput" => user_input::dispatch(js, &args, &hooks),
        "modelRoundRequest" => model_round_request::dispatch(js, args, hooks),
        "modelRoundResult" => model_round_result::dispatch(js, args, hooks),
        _ => Err(js.error("TypeError", "Unknown Core agent JavaScript bridge method")),
    }
}

pub(super) fn iterator_method<J: Js>(js: J, target: &J::Value, callback: J::Value) -> JsResult<J, ()> {
    let key = js.get(&js.global_value("Symbol")?, "asyncIterator")?;
    js.call(&js.global_value("Reflect")?, "set", &[target.clone(), key, callback])?;
    Ok(())
}

pub(super) fn overlay<J: Js>(js: J, source: J::Value, fields: &[(&str, J::Value)]) -> JsResult<J> {
    let result = js.object()?;
    js.spread(&result, source)?;
    for (key, value) in fields {
        js.set(&result, key, value)?;
    }
    Ok(result)
}

pub(super) fn sync_iterator<J: Js>(js: J, items: &J::Value) -> JsResult<J> {
    let key = js.get(&js.global_value("Symbol")?, "iterator")?;
    let object = js.global_call("Object", std::slice::from_ref(items))?;
    let method = js.call(&js.global_value("Reflect")?, "get", &[object, key, items.clone()])?;
    js.invoke(&method, items, &[])
}

/// A protocol step must give an object. Without this check a bad iterator never ends.
fn checked_object<J: Js>(js: J, value: J::Value, problem: impl FnOnce(&str) -> String) -> JsResult<J> {
    if matches!(js.type_of(&value), Type::Object | Type::Function) {
        return Ok(value);
    }
    let shown = js.text(&js.global_call("String", std::slice::from_ref(&value))?);
    Err(js.error("TypeError", &problem(&shown.unwrap_or_default())))
}

/// The items of `for (const item of items)`.
fn each<J: Js>(js: J, items: &J::Value) -> JsResult<J, Vec<J::Value>> {
    if js.is_array(items)? {
        js.elements(items)
    } else {
        collect(js, items)
    }
}

/// Read a value to its end with its own iterator.
fn collect<J: Js>(js: J, items: &J::Value) -> JsResult<J, Vec<J::Value>> {
    let iterator = checked_object(js, sync_iterator(js, items)?, |_| {
        "Result of the Symbol.iterator method is not an object".into()
    })?;
    let next = js.get(&iterator, "next")?;
    let mut values = Vec::new();
    loop {
        let step = checked_object(js, js.invoke(&next, &iterator, &[])?, |shown| {
            format!("Iterator result {shown} is not an object")
        })?;
        if js.truthy(&js.get(&step, "done")?) {
            return Ok(values);
        }
        values.push(js.get(&step, "value")?);
    }
}

/// `"names" in tools`, with the error of the operator for a value that is no object.
fn is_catalog<J: Js>(js: J, tools: &J::Value) -> JsResult<J, bool> {
    if matches!(js.type_of(tools), Type::Object | Type::Function) {
        return js.has(tools, "names");
    }
    let shown = js.text(&js.global_call("String", std::slice::from_ref(tools))?);
    let shown = shown.unwrap_or_default();
    Err(js.error(
        "TypeError",
        &format!("Cannot use 'in' operator to search for 'names' in {shown}"),
    ))
}

pub(super) fn close_iterator<J: Js>(js: J, iterator: &J::Value) {
    if let Err(error) = js.opt_call(iterator, "return", &[]) {
        let _ = js.caught(error);
    }
}
