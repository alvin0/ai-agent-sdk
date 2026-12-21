//! Team helper policies: worker outcome codes and failures, message, argument and name checks,
//! retention, spawn observation, result claims, board notices and tools, the lead session and
//! the team observation view. Host values and effects arrive through `hooks`.

mod board;
mod board_state;
mod capabilities;
mod claims;
mod coverage;
mod managed_input;
mod observation;
mod spawn_queue;
mod workers;

use super::super::{Js, JsResult, Type, callback::bind_callback};

const WORKER_STATUS: [&str; 5] = ["pending", "running", "completed", "failed", "closed"];
const SETTLED_STATE: f64 = 2.0;

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let method = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let (family, action) = method.split_once('.').unwrap_or((method.as_str(), ""));
    match family {
        "outcome" => outcome(js, action, &args, &hooks),
        "common" => common(js, action, &args, &hooks),
        "validate" => validation(js, action, &args, &hooks),
        "claims" => claims::create(js, hooks),
        "notices" => board::notices(js, action, &args, &hooks),
        "board" => board_state::dispatch(js, action, &args, &hooks),
        "queue" => spawn_queue::dispatch(js, action, &args, &hooks),
        "boardTools" => board::tools(
            js,
            &hooks,
            [js.get(&args, "1")?, js.get(&args, "2")?, js.get(&args, "3")?],
        ),
        "observation" => observation::dispatch(js, action, &args, &hooks),
        _ => managed(js, (family, action), &args, &hooks),
    }
}

/// Managed worker helpers: inputs, capabilities, coverage, reports, waits and owner bindings.
fn managed<J: Js>(js: J, (family, action): (&str, &str), args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    match family {
        "coverage" => coverage::dispatch(js, action, args, hooks),
        "input" => managed_input::input(js, action, args, hooks),
        "caps" => capabilities::caps(js, action, args, hooks),
        "batch" => capabilities::batch(js, action, args, hooks),
        "reports" => workers::reports(js, action, args, hooks),
        "lifecycle" => workers::lifecycle(js, action, args, hooks),
        "progressTool" => workers::progress_tool(js, action, args, hooks),
        "bind" => workers::bindings(js, action, args, hooks),
        _ => Err(js.error("TypeError", "Unknown team helper command")),
    }
}

fn hook<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.call(hooks, name, args)
}

/// `hooks.agentPolicy(operation, input)`.
fn policy<J: Js>(js: J, hooks: &J::Value, operation: &str, input: J::Value) -> JsResult<J> {
    hook(js, hooks, "agentPolicy", &[js.string(operation), input])
}

/// `hooks.agentPolicy(operation, input, effect)`.
fn policy_with<J: Js>(js: J, hooks: &J::Value, (operation, input): (&str, J::Value), effect: J::Value) -> JsResult<J> {
    hook(js, hooks, "agentPolicy", &[js.string(operation), input, effect])
}

fn outcome<J: Js>(js: J, action: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let first = js.get(args, "1")?;
    match action {
        "errorMessage" => error_message(js, first),
        "asJson" => Ok(first),
        "statusCode" => Ok(js.number(status_code(js, &first))),
        "state" => worker_state(js, hooks, &first),
        "settled" => {
            let state = worker_state(js, hooks, &first)?;
            // The settled flag is the second bit of the runtime's small state mask.
            let state = js.numeric(&state).unwrap_or_default();
            Ok(js.boolean((state / SETTLED_STATE).floor() % 2.0 == 1.0))
        }
        "failure" => worker_failure(js, hooks, first, js.get(args, "2")?),
        "evidence" => {
            for key in ["status", "result", "error"] {
                let evidence = js.get(&first, "evidence")?;
                js.set(&evidence, key, &js.get(&first, key)?)?;
            }
            Ok(js.undefined())
        }
        _ => Err(js.error("TypeError", "Unknown team outcome command")),
    }
}

/// `error instanceof Error ? error.message : String(error)`.
fn error_message<J: Js>(js: J, error: J::Value) -> JsResult<J> {
    if js.is_instance(&error, &js.global_value("Error")?)? {
        return js.get(&error, "message");
    }
    js.global_call("String", &[error])
}

fn status_code<J: Js>(js: J, status: &J::Value) -> f64 {
    let status = js.text(status).unwrap_or_default();
    WORKER_STATUS
        .iter()
        .position(|known| *known == status)
        .map_or(f64::from(u32::MAX), |code| code as f64)
}

fn worker_state<J: Js>(js: J, hooks: &J::Value, status: &J::Value) -> JsResult<J> {
    let runtime = hook(js, hooks, "requireTeamRuntime", &[])?;
    js.call(&runtime, "managedWorkerState", &[js.number(status_code(js, status))])
}

/// Why a worker's run did not produce an answer, or `undefined` when it did.
fn worker_failure<J: Js>(js: J, hooks: &J::Value, response: J::Value, require_text: J::Value) -> JsResult<J> {
    let reason = js.get(&js.get(&response, "outcome")?, "reason")?;
    let facts = js.record(&[("kind", js.get(&reason, "kind")?), ("requireText", require_text)])?;
    let state = js.record(&[("response", response), ("reason", reason)])?;
    let effect = bind_callback(js, &state, move |[state, kind, _]| {
        let response = js.get(&state, "response")?;
        let reason = js.get(&state, "reason")?;
        match js.text(&kind).as_deref() {
            Some("message") => js.get(&js.get(&reason, "failure")?, "message"),
            Some("budget") => js.global_call("String", &[js.get(&reason, "budget")?]),
            Some("completed") => Ok(js.boolean(js.truthy(&js.get(&js.get(&response, "outcome")?, "completed")?))),
            Some("blank") => {
                let text = js.call(&js.get(&response, "text")?, "trim", &[])?;
                Ok(js.boolean(js.equal(&text, &js.string(""))))
            }
            _ => Err(js.error("Error", "Unexpected worker failure effect")),
        }
    })?;
    let failure = policy_with(js, hooks, ("teamWorkerFailure", facts), effect)?;
    Ok(if js.nullish(&failure) { js.undefined() } else { failure })
}

fn common<J: Js>(js: J, action: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let first = js.get(args, "1")?;
    match action {
        "freeze" => hook(js, hooks, "deepFreeze", &[first]),
        "messageSchema" => policy(js, hooks, "teamMessageSchema", first),
        "byteLength" => byte_length(js, first),
        "cloneFreeze" => clone_freeze(js, hooks, first),
        "optionalDeadline" => optional_deadline(js, first),
        "deadlineOrNever" => {
            let deadline = optional_deadline(js, first)?;
            if !js.nullish(&deadline) {
                return Ok(deadline);
            }
            js.get(&js.new_instance("AbortController", &[])?, "signal")
        }
        "memberName" => {
            let value = text_or_null(js, first);
            let facts = js.record(&[
                ("kind", js.string("name")),
                ("label", js.string("A2A member name")),
                ("value", value),
            ])?;
            policy(js, hooks, "teamValidate", facts)
        }
        "emptyObject" => empty_object(js, hooks, first, js.get(args, "2")?),
        "messageContent" => message_content(js, hooks, first, js.get(args, "2")?),
        _ => Err(js.error("TypeError", "Unknown team common command")),
    }
}

/// UTF-8 length of `JSON.stringify(value)`; values JSON cannot represent encode as `""`.
fn byte_length<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    let json = js.stringify(value)?;
    Ok(js.number(js.utf8_bytes(&json).unwrap_or_default()))
}

fn clone_freeze<J: Js>(js: J, hooks: &J::Value, value: J::Value) -> JsResult<J> {
    hook(js, hooks, "deepFreeze", &[js.global_call("structuredClone", &[value])?])
}

fn optional_deadline<J: Js>(js: J, ms: J::Value) -> JsResult<J> {
    if js.is_undefined(&ms) {
        return Ok(js.undefined());
    }
    js.call(&js.global_value("AbortSignal")?, "timeout", &[ms])
}

fn text_or_null<J: Js>(js: J, value: J::Value) -> J::Value {
    if js.type_of(&value) == Type::String {
        value
    } else {
        js.null()
    }
}

/// `agentPolicy('teamValidate', { kind, label, value, limit, local })`.
fn validate<J: Js>(
    js: J,
    hooks: &J::Value,
    [kind, label, value]: [J::Value; 3],
    limit: (J::Value, J::Value),
) -> JsResult<J, ()> {
    let facts = js.record(&[
        ("kind", kind),
        ("label", label),
        ("value", value),
        ("limit", limit.0),
        ("local", limit.1),
    ])?;
    policy(js, hooks, "teamValidate", facts)?;
    Ok(())
}

fn plain_object<J: Js>(js: J, value: &J::Value) -> JsResult<J, bool> {
    Ok(js.type_of(value) == Type::Object && !js.is_array(value)?)
}

/// `validateTeamObject(value, label)`.
fn object<J: Js>(js: J, hooks: &J::Value, value: J::Value, label: J::Value) -> JsResult<J> {
    let plain = js.boolean(plain_object(js, &value)?);
    validate(
        js,
        hooks,
        [js.string("object"), label, plain],
        (js.undefined(), js.undefined()),
    )?;
    Ok(value)
}

/// `validateTeamText(value, label, limit, local)`.
fn text<J: Js>(js: J, hooks: &J::Value, [value, label]: [J::Value; 2], limit: (J::Value, J::Value)) -> JsResult<J> {
    let checked = text_or_null(js, value.clone());
    validate(js, hooks, [js.string("text"), label, checked], limit)?;
    Ok(value)
}

fn empty_object<J: Js>(js: J, hooks: &J::Value, raw: J::Value, label: J::Value) -> JsResult<J> {
    let label = js.text(&label).unwrap_or_default();
    let value = object(js, hooks, raw, js.string(&format!("{label} arguments")))?;
    let keys = bind_callback(js, &value, move |[value, _, _]| {
        js.call(&js.global_value("Object")?, "keys", &[value])
    })?;
    let facts = js.record(&[("kind", js.string("empty")), ("label", js.string(&label))])?;
    policy_with(js, hooks, ("teamArguments", facts), keys)?;
    Ok(value)
}

fn message_content<J: Js>(js: J, hooks: &J::Value, value: J::Value, max_bytes: J::Value) -> JsResult<J> {
    let effect = bind_callback(js, &value, move |[value, key, _]| match js.text(&key).as_deref() {
        Some("bytes") => byte_length(js, value),
        Some("text") => Ok(text_or_null(js, value)),
        _ => {
            let filled = js.is_array(&value)?
                && js
                    .numeric(&js.get(&value, "length")?)
                    .is_some_and(|length| length > 0.0);
            Ok(js.boolean(filled))
        }
    })?;
    let content = policy_with(js, hooks, ("teamMessageContent", max_bytes), effect)?;
    clone_freeze(js, hooks, if js.nullish(&content) { value } else { content })
}

fn validation<J: Js>(js: J, action: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let [first, second, third, fourth] = [
        js.get(args, "1")?,
        js.get(args, "2")?,
        js.get(args, "3")?,
        js.get(args, "4")?,
    ];
    let none = || (js.undefined(), js.undefined());
    let checked =
        |kind: &str, label: J::Value, value: J::Value| validate(js, hooks, [js.string(kind), label, value], none());
    match action {
        "team" => {
            let local = js.get(args, "5")?;
            validate(js, hooks, [first, second, third], (fourth, local))?;
            Ok(js.undefined())
        }
        "stringArray" => string_array(js, hooks, first, second),
        "spawnContext" => {
            checked("context", js.string(""), text_or_null(js, first.clone()))?;
            Ok(first)
        }
        "memberName" => {
            checked("name", js.string("managed agent name"), text_or_null(js, first.clone()))?;
            Ok(first)
        }
        "object" => object(js, hooks, first, second),
        "text" => text(js, hooks, [first, second], (third, fourth)),
        "positive" => {
            let number = if js.type_of(&first) == Type::Number {
                first.clone()
            } else {
                js.null()
            };
            checked("positive", second, number)?;
            Ok(first)
        }
        "offset" => dependency_offset(js, &first, &second),
        _ => Err(js.error("TypeError", "Unknown team validation command")),
    }
}

/// Every entry checked as non-empty text through the array's own `map`.
fn string_array<J: Js>(js: J, hooks: &J::Value, value: J::Value, label: J::Value) -> JsResult<J> {
    let label = js.text(&label).unwrap_or_default();
    if !js.is_array(&value)? {
        return Err(js.error("TypeError", &format!("{label} must be an array of strings")));
    }
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("label", js.string(&format!("{label} entry"))),
    ])?;
    let check = bind_callback(js, &state, move |[state, entry, _]| {
        let none = (js.undefined(), js.undefined());
        text(js, &js.get(&state, "hooks")?, [entry, js.get(&state, "label")?], none)
    })?;
    js.call(&value, "map", &[check])
}

/// Rejects offsets past the end or inside a surrogate pair, comparing and indexing as JavaScript does.
fn dependency_offset<J: Js>(js: J, text: &J::Value, offset: &J::Value) -> JsResult<J> {
    let length = js.numeric(&js.get(text, "length")?).unwrap_or(f64::NAN);
    let position = js
        .numeric(&js.global_call("Number", std::slice::from_ref(offset))?)
        .unwrap_or(f64::NAN);
    let inside = position > 0.0 && {
        let key = js
            .text(&js.global_call("String", std::slice::from_ref(offset))?)
            .unwrap_or_default();
        let unit = js.get(text, &key)?;
        js.type_of(&unit) == Type::String
            && js
                .numeric(&js.call(&unit, "charCodeAt", &[js.number(0.0)])?)
                .is_some_and(|unit| (f64::from(0xDC00)..=f64::from(0xDFFF)).contains(&unit))
    };
    if position > length || inside {
        return Err(js.error("RangeError", "offset must be a valid character boundary"));
    }
    Ok(js.undefined())
}
