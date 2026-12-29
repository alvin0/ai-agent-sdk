//! Packet and error representation for registry policy clients.
use super::plugin::{self, Action, Admission, Dispatch, Rejection};
use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};
use serde_json::{Value, json};

fn action_name(action: Action) -> &'static str {
    match action {
        Action::Stage => "stage",
        Action::Setup => "setup",
        Action::Prepare => "prepare",
        Action::Rollback => "rollback",
        Action::Commit => "commit",
        Action::Remove => "remove",
        Action::Notify => "notify",
        Action::Cleanup => "cleanup",
    }
}

pub(super) fn install(host: &mut PolicyEffect<'_>) -> PolicyResult {
    plugin::install(|action| host(action_name(action), Value::Null).map(drop))?;
    Ok(Value::Null)
}

pub(super) fn uninstall(host: &mut PolicyEffect<'_>) -> PolicyResult {
    plugin::uninstall(|action| host(action_name(action), Value::Null).map(drop))?;
    Ok(Value::Null)
}

pub(super) fn admit(input: &Value) -> PolicyResult {
    let check: Admission =
        serde_json::from_value(input.clone()).map_err(|error| policy_fault("TypeError", error.to_string()))?;
    check.check().map_err(reject)?;
    Ok(Value::Null)
}

fn model(code: &str, message: &str) -> Value {
    json!({"name":"ModelError","code":code,"message":message})
}

fn reject(error: Rejection) -> Value {
    match error {
        Rejection::InvalidId => policy_fault("PluginId", "plugin id must be a non-empty trimmed string"),
        Rejection::Plugin(reason) => policy_fault("PluginError", reason),
        Rejection::Conflict => policy_fault("RouteConflict", "is already staged"),
        Rejection::InvalidMiddleware => policy_fault("TypeError", "plugin middleware must be a function"),
        Rejection::Model { code, message } => model(code, message),
    }
}

pub(super) fn defaults(input: &Value) -> PolicyResult {
    Ok(json!(plugin::adapter_default(
        input.get("explicit") == Some(&Value::Bool(true)),
        input.get("resolved") == Some(&Value::Bool(true))
    )))
}

pub(super) fn dispatch(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let result = plugin::dispatch(input == true, || host("equal", Value::Null).map(|value| value == true))?;
    let message = match result {
        Dispatch::Ready => return Ok(Value::Null),
        Dispatch::Repeated => "a prepared call can only be dispatched once",
        Dispatch::Changed => "prepared call config changed before adapter dispatch",
    };
    Err(model("INVALID_PREPARED_CALL", message))
}

pub(super) fn registration_route(input: &Value) -> PolicyResult {
    let verdict = super::policy::registration_route(
        input.get("nonempty") == Some(&Value::Bool(true)),
        input.get("duplicate") == Some(&Value::Bool(true)),
        input.get("occupied") == Some(&Value::Bool(true)),
    );
    use super::policy::Route;
    match verdict {
        Route::Vacant => Ok(Value::Null),
        Route::Invalid => Err(model(
            "INVALID_ADAPTER",
            "adapter provider route names must be non-empty strings",
        )),
        Route::Duplicate => {
            Err(json!({"name":"RouteConflict","code":"DUPLICATE_ADAPTER","message":"is already registered"}))
        }
    }
}
