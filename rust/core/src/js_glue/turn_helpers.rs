//! Small turn-loop helpers: the retry state around a model round, the
//! accounting usage stop, public run events and runtime error shapes.

use super::{Js, JsResult, Type, promise::promise};
use crate::permission::{PostToolPolicy, approval_policy, post_tool_policy};

const USAGE_REQUIRED: &str = "USAGE_REQUIRED";
const USAGE_REQUIRED_MESSAGE: &str = "provider usage is required by the configured run policy";

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let input = js.elements(&js.get_static(args, "1")?)?;
    let at = |index: usize| input.get(index).cloned().unwrap_or_else(|| js.undefined());
    let hooks = js.get_static(args, "2")?;
    match operation.as_str() {
        "requestRound" => request_round(js, hooks, at(0), at(1)),
        "usageStop" => usage_stop(js, &at(0)),
        "withoutRunReport" => without_run_report(js, at(0)),
        "codedError" => {
            let error = js.construct(&js.global_value("Error")?, &[at(0), js.record(&[("cause", at(2))])?])?;
            js.set_static(&error, "code", &at(1))?;
            Ok(error)
        }
        "now" => js.call(&js.new_instance("Date", &[])?, "toISOString", &[]),
        "serializedBytes" => serialized_bytes(js, at(0)),
        "toolFromSchema" => tool_from_schema(js, &hooks, &at(0), at(1)),
        "joinSystem" => join_system(js, &at(0)),
        "sameResource" => same_resource(js, &at(0), &at(1)),
        "scheduleMode" => Ok(match js.text(&at(0)).as_deref() {
            Some("unprepared") => js.number(0.0),
            Some("exclusive") => js.number(1.0),
            Some("parallel") => js.number(2.0),
            _ => js.undefined(),
        }),
        "accountingError" => accounting_error(js, &hooks, [at(0), at(1), at(2)]),
        "additionalInstructions" => additional_instructions(js, &hooks, &at(0)),
        "postToolMatch" => {
            let expected = match js.text(&at(1)).as_deref() {
                Some("accept") => Some(PostToolPolicy::Accept),
                Some("replace") => Some(PostToolPolicy::Replace),
                Some("block") => Some(PostToolPolicy::Block),
                _ => None,
            };
            let kind = js.get_static(&at(0), "kind")?;
            Ok(js.boolean(expected == Some(post_tool_policy(&label(js, &kind)))))
        }
        "approval" => Ok(js.number(f64::from(approval_policy(&label(js, &at(0))) as u32))),
        _ => Err(js.error("TypeError", "Unknown turn helper operation")),
    }
}

fn resolved<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Promise")?, "resolve", &[value])
}

/// Reconcile program context, run the round, and track consecutive failures.
fn request_round<J: Js>(js: J, hooks: J::Value, state: J::Value, input: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let reconcile = js.get_static(&state, "reconcileProgramContext")?;
        if !js.nullish(&reconcile) {
            let step = js.numeric(&js.get_static(&input, "step")?).unwrap_or(f64::NAN);
            let pending = js.invoke(&reconcile, &state, &[js.number(step - 1.0)])?;
            scope.wait_result(resolved(js, pending)).await?;
        }
        let round = js.call(&hooks, "modelRound", std::slice::from_ref(&input))?;
        let round = scope.wait_result(resolved(js, round)).await?;
        let kind = js.text(&js.get_static(&js.get_static(&round, "finish")?, "kind")?);
        match kind.as_deref() {
            Some("error") => {
                let failures = js
                    .numeric(&js.get_static(&state, "consecutiveFailures")?)
                    .unwrap_or(f64::NAN);
                js.set_static(&state, "consecutiveFailures", &js.number(failures + 1.0))?;
            }
            Some("aborted") => {}
            _ => js.set_static(&state, "consecutiveFailures", &js.number(0.0))?,
        }
        Ok(round)
    })
}

/// Maintenance and main model calls share mandatory usage policy, not token caps.
fn usage_stop<J: Js>(js: J, accounting: &J::Value) -> JsResult<J> {
    let stop = if js.nullish(accounting) {
        js.undefined()
    } else {
        js.get_static(accounting, "usageStop")?
    };
    if js.nullish(&stop) {
        return Ok(js.undefined());
    }
    if js.truthy(&js.get_static(&stop, "usageRequired")?) {
        let failure = js.record(&[
            ("code", js.string(USAGE_REQUIRED)),
            ("message", js.string(USAGE_REQUIRED_MESSAGE)),
        ])?;
        return js.record(&[("kind", js.string("error")), ("failure", failure)]);
    }
    if js.truthy(&js.get_static(&stop, "usageUnavailable")?) {
        let call = js.get_static(&js.get_static(&stop, "report")?, "modelCallId")?;
        return js.record(&[("kind", js.string("usage-unavailable")), ("modelCallId", call)]);
    }
    Ok(js.undefined())
}

/// The event without its terminal run report, frozen; other events pass unchanged.
fn without_run_report<J: Js>(js: J, event: J::Value) -> JsResult<J> {
    if !js.has(&event, "report")? {
        return Ok(event);
    }
    let rest = js.object()?;
    js.spread(&rest, event)?;
    js.call(
        &js.global_value("Reflect")?,
        "deleteProperty",
        &[rest.clone(), js.string("report")],
    )?;
    js.call(&js.global_value("Object")?, "freeze", &[rest])
}

/// UTF-8 size of the value's JSON text.
fn serialized_bytes<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    let json = js.call(&js.global_value("JSON")?, "stringify", &[value])?;
    if js.is_undefined(&json) {
        return Err(js.error("TypeError", "value is not JSON serializable"));
    }
    let bytes = js.text(&json).map_or(0, |text| text.len());
    // JavaScript strings stay far below 4 GiB of UTF-8.
    Ok(js.number(f64::from(u32::try_from(bytes).unwrap_or(u32::MAX))))
}

/// A tool whose JSON Schema and validator come from one schema library value.
fn tool_from_schema<J: Js>(js: J, hooks: &J::Value, schema: &J::Value, definition: J::Value) -> JsResult<J> {
    let parse = js.call(&js.get_static(schema, "parse")?, "bind", std::slice::from_ref(schema))?;
    let tool = js.object()?;
    js.spread(&tool, definition)?;
    js.set_static(&tool, "parameters", &js.get_static(schema, "jsonSchema")?)?;
    js.set_static(&tool, "parse", &parse)?;
    js.call(hooks, "defineTool", &[tool])
}

/// Non-empty system prompt parts, separated by a blank line.
fn join_system<J: Js>(js: J, parts: &J::Value) -> JsResult<J> {
    let mut kept = Vec::new();
    for part in js.elements(parts)? {
        if !js.is_undefined(&part)
            && js
                .numeric(&js.get_static(&part, "length")?)
                .is_some_and(|length| length > 0.0)
        {
            kept.push(js.text(&part).unwrap_or_default());
        }
    }
    Ok(js.string(&kept.join("\n\n")))
}

/// Whether two skills resolve resources from the same base.
fn same_resource<J: Js>(js: J, left: &J::Value, right: &J::Value) -> JsResult<J> {
    let field = |location: &J::Value, key: &'static str| -> JsResult<J> {
        let base = js.get_static(location, "resourceBase")?;
        if js.nullish(&base) {
            Ok(js.undefined())
        } else {
            js.get_static(&base, key)
        }
    };
    let same = js.equal(&field(left, "kind")?, &field(right, "kind")?)
        && js.equal(&field(left, "value")?, &field(right, "value")?);
    Ok(js.boolean(same))
}

/// A frozen support-safe accounting failure; a cause contributes only its types.
fn accounting_error<J: Js>(js: J, hooks: &J::Value, [message, code, cause]: [J::Value; 3]) -> JsResult<J> {
    let error = js.record(&[
        ("type", js.string("AgentAccountingError")),
        ("message", message),
        ("code", code),
    ])?;
    if !js.is_undefined(&cause) {
        let record = js.call(hooks, "safeErrorRecord", std::slice::from_ref(&cause))?;
        let types = js.get_static(&record, "causeTypes")?;
        let types = if js.nullish(&types) {
            let record = js.call(hooks, "safeErrorRecord", &[cause])?;
            js.array(&[js.get_static(&record, "type")?])?
        } else {
            types
        };
        js.set_static(&error, "causeTypes", &types)?;
    }
    js.call(&js.global_value("Object")?, "freeze", &[error])
}

/// A policy label: the string itself, or empty for any other value.
fn label<J: Js>(js: J, value: &J::Value) -> String {
    if js.type_of(value) == Type::String {
        js.text(value).unwrap_or_default()
    } else {
        String::new()
    }
}

/// A run's validated additional instructions, or `undefined` when none were given.
fn additional_instructions<J: Js>(js: J, hooks: &J::Value, value: &J::Value) -> JsResult<J> {
    let text = if js.type_of(value) == Type::String {
        value.clone()
    } else {
        js.null()
    };
    let input = js.record(&[("missing", js.boolean(js.is_undefined(value))), ("text", text)])?;
    let captured = js.call(hooks, "agentPolicy", &[js.string("additionalInstructions"), input])?;
    Ok(if js.nullish(&captured) {
        js.undefined()
    } else {
        captured
    })
}
