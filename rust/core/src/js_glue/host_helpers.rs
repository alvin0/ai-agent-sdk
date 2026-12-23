//! Host helper policies: error and observation-error value inspection for Rust policies, and
//! provider registry support (registration handles, adapter checks, retry evidence).
//! Host values and effects arrive through `hooks`.

mod agent_task;
mod definition;
mod facts;
mod inspect;
pub(super) use inspect::error_policy;
pub(super) mod integration;
mod json;
mod mcp_bridge;
mod model_input;
mod node_bridge;
mod program_sections;
mod registry;
mod roles;
pub(super) mod routes;
mod schema;
mod shield;
mod team;
mod team_arguments;
mod validation;
mod work_clock;

use super::{Js, JsResult, Type, callback::bind_callback};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let action = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let inputs = js.get_static(args, "1")?;
    let hooks = js.get_static(args, "2")?;
    let at = |index: &'static str| js.get_static(&inputs, index);
    match action.as_str() {
        "modelError" => inspect::model_error(js, [at("0")?, at("1")?, at("2")?]),
        "errorPolicy" => inspect::error_policy(js, &hooks, [at("0")?, at("1")?, at("2")?]),
        "scalar" => Ok(scalar(js, at("0")?)),
        "safeError" => inspect::safe_error(js, &hooks, at("0")?, &at("1")?),
        "routeStore" => routes::store(js, at("0")?, at("1")?, hooks),
        "admitTool" => definition::admit(js, at("0")?, at("1")?, hooks),
        "toolSchema" => schema::capture(js, [at("0")?, at("1")?], None, &hooks),
        "jsonValue" => json::snapshot(js, [at("0")?, at("1")?, at("2")?], false),
        "jsonObject" => json::snapshot(js, [at("0")?, at("1")?, at("2")?], true),
        "validateErrorFacts" => facts::validate(js, &hooks, [at("0")?, at("1")?, at("2")?, at("3")?, at("4")?]),
        "assignErrorFacts" => facts::assign(js, [at("0")?, at("1")?, at("2")?]),
        "operationCounts" => facts::operation_counts(js, &hooks, at("0")?, at("1")?),
        "composeTeam" => team::compose(js, &hooks, at("0")?),
        "projectCallInput" => model_input::project(js, &hooks, at("0")?, at("1")?),
        "messageTool" => team_arguments::message_tool(js, &hooks, at("0")?),
        "waitTool" => team_arguments::wait_tool(js, &hooks, at("0")?),
        "turnClock" => work_clock::clock(js),
        "managedRolePresets" => roles::presets(js, &at("0")?),
        "modeRecord" => validation::record(js, at("0")?, at("1")?),
        "requiredString" => validation::required_string(js, at("0")?, at("1")?),
        "positiveFinite" => validation::positive_finite(js, at("0")?, at("1")?),
        "agentModeValue" => validation::mode(js, &hooks, at("0")?),
        "agentMaxTurns" => validation::max_turns(js, &hooks, at("0")?),
        "agentTask" => agent_task::run(js, &hooks, [at("0")?, at("1")?, at("2")?, at("3")?, at("4")?, at("5")?]),
        "mcpServer" => mcp_bridge::server(js, &hooks, at("0")?),
        "mcpServerBridge" => mcp_bridge::bridge(js, &hooks, at("0")?),
        "integrationBegin" | "integrationPair" => integration::begin(
            js,
            action == "integrationPair",
            [at("0")?, at("1")?, at("2")?, at("3")?],
        ),
        "integrationCode" => integration::error_code(js, &hooks, at("0")?, at("1")?),
        "integrationChild" => integration::child(js, &hooks, at("0")?, at("1")?),
        "programSections" => program_sections::sections(js, &hooks, at("0")?, at("1")?),
        "nodePackageBridge" => node_bridge::bridge(js, &hooks, at("0")?),
        "shieldControlTools" => shield::shield(js, &hooks, &at("0")?),
        "registrationHandle" => registry::handle(js, &hooks, at("0")?, at("1")?),
        "validateAdapter" => registry::validate_adapter(js, &hooks, at("0")?, at("1")?),
        "registrationEvidence" => registry::evidence(js, at("0")?),
        "positive" => registry::positive(js, &hooks, at("0")?, at("1")?),
        "runtimeDefaults" => registry::defaults(js, &hooks, at("0")?),
        _ => Err(js.error("TypeError", "Unknown host helper operation")),
    }
}

/// `typeof value`, telling BigInt and Symbol apart by their wrappers.
pub(super) fn type_name<J: Js>(js: J, value: &J::Value) -> JsResult<J, &'static str> {
    Ok(match js.type_of(value) {
        Type::Undefined => "undefined",
        Type::Null | Type::Object => "object",
        Type::Boolean => "boolean",
        Type::Number => "number",
        Type::String => "string",
        Type::Function => "function",
        Type::Other => {
            let bigint = js.global_value("BigInt")?;
            let boxed = js.global_call("Object", std::slice::from_ref(value))?;
            if js.type_of(&bigint) == Type::Function && js.is_instance(&boxed, &bigint)? {
                "bigint"
            } else {
                "symbol"
            }
        }
    })
}

/// Strings and numbers pass; every other value is `null`.
pub(super) fn scalar<J: Js>(js: J, value: J::Value) -> J::Value {
    if matches!(js.type_of(&value), Type::String | Type::Number) {
        value
    } else {
        js.null()
    }
}

fn object_like<J: Js>(js: J, value: &J::Value) -> bool {
    matches!(js.type_of(value), Type::Object | Type::Function)
}

/// Handles for host values a policy walks: equal values share a handle, except `-0`.
fn handles<J: Js>(js: J) -> JsResult<J> {
    js.record_static(&[("values", js.array(&[])?), ("ids", js.new_instance("Map", &[])?)])
}

fn put<J: Js>(js: J, handles: &J::Value, value: J::Value) -> JsResult<J> {
    let values = js.get_static(handles, "values")?;
    let negative_zero = js.type_of(&value) == Type::Number
        && js
            .numeric(&value)
            .is_some_and(|number| number == 0.0 && number.is_sign_negative());
    if negative_zero {
        let length = js
            .numeric(&js.call_static(&values, "push", &[value])?)
            .unwrap_or_default();
        return Ok(js.number(length - 1.0));
    }
    let ids = js.get_static(handles, "ids")?;
    let id = js.call_static(&ids, "get", std::slice::from_ref(&value))?;
    if !js.is_undefined(&id) {
        return Ok(id);
    }
    let length = js
        .numeric(&js.call_static(&values, "push", std::slice::from_ref(&value))?)
        .unwrap_or_default();
    let id = js.number(length - 1.0);
    js.call_static(&ids, "set", &[value, id.clone()])?;
    Ok(id)
}

fn take<J: Js>(js: J, handles: &J::Value, id: &J::Value) -> JsResult<J> {
    let key = js
        .text(&js.global_call("String", std::slice::from_ref(id))?)
        .unwrap_or_default();
    js.get(&js.get_static(handles, "values")?, &key)
}

/// `value => put(value)` for `Array.prototype.map`.
fn putter<J: Js>(js: J, handles: &J::Value) -> JsResult<J> {
    bind_callback(js, handles, move |[handles, value, _]| put(js, &handles, value))
}
