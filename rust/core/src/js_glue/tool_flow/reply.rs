//! What user code returned or threw for a tool call. The reads keep the order
//! in which a result is bounded: its outline, each block, then a detached copy.
//! The engine holds the accepted value to the rules of a history entry.
use super::*;
pub(super) use crate::js_glue::hook_decision::field;

const LOSSY: [&str; 2] = [
    "tool result could not be detached as lossless structured data",
    "INVALID_TOOL_RESULT",
];

fn is_text<J: Js>(js: J, block: &J::Value) -> JsResult<J, bool> {
    Ok(js.equal(&field(js, block, "type")?, &js.string("text")))
}

fn blocks<J: Js>(js: J, content: &J::Value) -> JsResult<J, ()> {
    if js.nullish(content) {
        field(js, content, "reduce")?;
    }
    if !js.is_array(content)? {
        return Err(js.error("TypeError", "content.reduce is not a function"));
    }
    for block in js.elements(content)? {
        if is_text(js, &block)? {
            field(js, &field(js, &block, "text")?, "length")?;
        }
    }
    Ok(())
}

/// Can the engine read this content as a list of blocks?
fn readable<J: Js>(js: J, content: &J::Value) -> JsResult<J, bool> {
    if js.type_of(content) != Type::Object || !js.is_array(content)? {
        return Ok(false);
    }
    for block in js.elements(content)? {
        if js.type_of(&block) != Type::Object || js.type_of(&js.get_static(&block, "type")?) != Type::String {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A program reads the value of a nested call, never its content.
fn nested<J: Js>(js: J, host: &J::Value) -> JsResult<J, bool> {
    Ok(js.truthy(&js.get_static(host, "nested")?))
}

/// A failure with one text block can hold the default text of its error.
fn default_text<J: Js>(js: J, content: &J::Value) -> JsResult<J, bool> {
    if js.nullish(content) || !js.is_array(content)? {
        return Ok(false);
    }
    let [length, block] = js.read_slots(content, ["length", "0"])?;
    Ok(js.numeric(&length) == Some(1.0) && !js.nullish(&block) && is_text(js, &block)?)
}

/// A result must survive a structured copy and its trip through JSON.
fn detach<J: Js>(js: J, host: &J::Value, value: &J::Value) -> JsResult<J, ()> {
    let copy = || {
        js.packet_json("stringify", value.clone())?;
        js.call_static(host, "detachedFrozen", std::slice::from_ref(value))
    };
    let Err(error) = copy() else { return Ok(()) };
    let cause = js.record_static(&[("cause", js.caught(error)?)])?;
    let [message, code] = LOSSY.map(|text| js.string(text));
    let class = js.get_static(host, "ToolError")?;
    Err(js.throw(js.call_static(&class, "fatal", &[message, code, cause])?))
}

/// Check the result that an `around` hook returned.
pub(super) fn result<J: Js>(js: J, host: &J::Value, value: &J::Value) -> JsResult<J, ()> {
    let failed = js.truthy(&field(js, value, "isError")?);
    let content = field(js, value, "content")?;
    if failed && default_text(js, &content)? {
        field(js, &field(js, value, "error")?, "message")?;
    }
    if !nested(js, host)? {
        blocks(js, &content)?;
    }
    detach(js, host, value)
}

/// Check the metadata and the content that user code wrote for a result.
/// Return the content for the engine. Unreadable content of a nested call
/// becomes an empty list, because nothing shows it.
pub(super) fn authored<J: Js>(js: J, host: &J::Value, meta: &J::Value, content: Option<J::Value>) -> JsResult<J> {
    let Some(mut content) = content else {
        if !js.is_undefined(meta) {
            detach(js, host, &js.record_static(&[("meta", meta.clone())])?)?;
        }
        return Ok(js.undefined());
    };
    let nested = nested(js, host)?;
    if !nested {
        blocks(js, &content)?;
    }
    let parts = js.record_static(&[("meta", meta.clone()), ("content", content.clone())])?;
    detach(js, host, &parts)?;
    if nested && !readable(js, &content)? {
        content = js.array(&[])?;
    }
    Ok(content)
}

/// Keep the error of a result that no history can hold. The run ends on it
/// only when no review replaces the result.
pub(super) fn unshared<J: Js>(
    js: J,
    (host, result): (&J::Value, &J::Value),
    meta: J::Value,
    error: J::Error,
) -> JsResult<J, ()> {
    let fault = js.get_static(host, "fault")?;
    if js.is_undefined(&fault) {
        return Err(error);
    }
    let fault = js.invoke(&fault, &js.undefined(), &[js.caught(error)?])?;
    js.set_static(result, "unshared", &thrown(js, &fault)?)?;
    // The hooks see the metadata itself. The engine only needs to read past it.
    match js.packet_json("stringify", meta.clone()) {
        Ok(_) => js.set_static(result, "meta", &meta),
        Err(error) => js.caught(error).map(drop),
    }
}

fn code<J: Js>(js: J, cause: &J::Value) -> JsResult<J> {
    let code = error_code(js, cause)?;
    Ok(if js.is_undefined(&code) {
        js.string("TOOL_FAILED")
    } else {
        code
    })
}

/// The code that the author of a thrown value gave it.
pub(in crate::js_glue) fn error_code<J: Js>(js: J, cause: &J::Value) -> JsResult<J> {
    if js.type_of(cause) != Type::Object {
        return Ok(js.undefined());
    }
    match js.get_static(cause, "code") {
        Ok(code) if js.type_of(&code) == Type::String => Ok(code),
        Ok(_) => Ok(js.undefined()),
        Err(error) => js.caught(error).map(|_| js.undefined()),
    }
}

const UNREADABLE: &str = "tool failed with an unreadable error";

/// The text of a thrown value, or nothing for a value that no operation reads.
fn text<J: Js>(js: J, cause: &J::Value) -> JsResult<J, Option<J::Value>> {
    let read = || {
        let text = if js.is_instance(cause, &live(js, "Error")?)? {
            js.get_static(cause, "message")?
        } else {
            cause.clone()
        };
        js.global_call("String", &[text])
    };
    read().map(Some).or_else(|error| js.caught(error).map(|_| None))
}

/// The choice that a public tool error states. User code can throw a value
/// that no operation can inspect, so a failed read states no choice.
fn disposition<J: Js>(js: J, host: &J::Value, cause: &J::Value) -> JsResult<J> {
    let read = || {
        if js.is_instance(cause, &js.get_static(host, "ToolError")?)? {
            js.get_static(cause, "disposition")
        } else {
            Ok(js.undefined())
        }
    };
    let chosen = read().or_else(|error| js.caught(error).map(|_| js.undefined()))?;
    let known = js.text(&chosen);
    Ok(match known.as_deref() {
        Some("fatal" | "respond-to-model") => chosen,
        _ => js.undefined(),
    })
}

/// What the report of the run says about a thrown value, and the text of the value.
fn diagnosed<J: Js>(js: J, cause: &J::Value, host: &J::Value) -> JsResult<J, (J::Value, Option<J::Value>)> {
    let record = js
        .call_static(host, "safeErrorRecord", std::slice::from_ref(cause))
        .or_else(|error| {
            js.caught(error)?;
            js.record_static(&[("type", js.string("Error")), ("message", js.string(UNREADABLE))])
        })?;
    let [kind, message, label, retryable, status, causes] = js.read_slots(
        &record,
        ["type", "message", "code", "retryable", "status", "causeTypes"],
    )?;
    let text = text(js, cause)?;
    let shown = text.clone().unwrap_or_else(|| js.string("<unrenderable value>"));
    let diagnostic = js.record_static(&[("type", kind), ("message", message.clone())])?;
    for (key, value) in [
        ("code", label),
        ("retryable", retryable),
        ("status", status),
        ("causeTypes", causes),
    ] {
        optional(js, &diagnostic, key, value)?;
    }
    if !js.equal(&shown, &message) {
        js.set_static(&diagnostic, "text", &shown)?;
    }
    Ok((diagnostic, text))
}

/// Describe a thrown value that nobody keeps.
pub(in crate::js_glue) fn diagnostic<J: Js>(js: J, cause: &J::Value, host: &J::Value) -> JsResult<J> {
    diagnosed(js, cause, host).map(|(diagnostic, _)| diagnostic)
}

/// Keep a value that ends the run whatever it is. Nobody asks for its code
/// then, so no accessor of it runs.
pub(in crate::js_glue) fn ending<J: Js>(js: J, [errors, cause, host]: [J::Value; 3]) -> JsResult<J> {
    let (diagnostic, _) = diagnosed(js, &cause, &host)?;
    let length = js.call_static(&errors, "push", &[cause])?;
    js.record_static(&[
        ("error", js.number(js.numeric(&length).unwrap_or_default() - 1.)),
        ("diagnostic", diagnostic),
    ])
}

/// Keep a thrown value by its identity. Report its public code and message,
/// and the disposition that its author chose.
pub(super) fn fault<J: Js>(js: J, [errors, cause, host]: [J::Value; 3]) -> JsResult<J> {
    let (diagnostic, text) = diagnosed(js, &cause, &host)?;
    let code = code(js, &cause)?;
    let text = text.unwrap_or_else(|| js.string(UNREADABLE));
    let failure = js.record_static(&[("code", code), ("message", text)])?;
    let chosen = disposition(js, &host, &cause)?;
    // run-engine-tools.ts toolFaultSink
    let length = js.call_labeled(&errors, ("push", "errors.push"), &[cause])?;
    let fault = js.record_static(&[
        ("kind", js.string(super::label("/callbacks/fault"))),
        ("error", js.number(js.numeric(&length).unwrap_or_default() - 1.)),
        ("diagnostic", diagnostic),
        ("failure", failure),
    ])?;
    optional(js, &fault, "disposition", chosen)?;
    Ok(fault)
}

/// Read a thrown value as `instanceof` does. The error of that read takes the
/// place of a value that no operation can inspect.
fn inspected<J: Js>(js: J, cause: J::Value) -> JsResult<J, (J::Value, bool)> {
    match js.is_instance(&cause, &live(js, "Error")?) {
        Ok(_) => Ok((cause, true)),
        Err(error) => Ok((js.caught(error)?, false)),
    }
}

/// Record what a policy hook threw. An unreadable value ends the run.
pub(super) fn hook_fault<J: Js>(js: J, owner: &J::Value, cause: J::Value) -> JsResult<J> {
    let (cause, readable) = inspected(js, cause)?;
    let fault = js.call_static(owner, "fault", &[cause])?;
    if !readable {
        js.set_static(&fault, "disposition", &js.string("fatal"))?;
    }
    Ok(fault)
}

/// A failed child ends the run of its program. The run reports a fatal tool
/// error with the code and the message that the program reads, and keeps the
/// thrown value as the cause of that error.
pub(super) fn child_failure<J: Js>(js: J, [state, id, _]: [J::Value; 3]) -> JsResult<J> {
    let errors = js.get_static(&state, "errors")?;
    let (cause, _) = inspected(js, at(js, &errors, &id)?)?;
    let code = code(js, &cause)?;
    let message = text(js, &cause)?.unwrap_or_else(|| js.string(UNREADABLE));
    let class = js.get_static(&js.get_static(&state, "executionHost")?, "ToolError")?;
    let options = js.record_static(&[("cause", cause)])?;
    let fatal = js.call_static(&class, "fatal", &[message.clone(), code.clone(), options])?;
    let index = js.numeric(&id).unwrap_or_default().to_string();
    js.set(&errors, &index, &fatal)?;
    js.record_static(&[("ok", js.boolean(false)), ("code", code), ("message", message)])
}

/// The fields of a fault without its discriminant.
pub(in crate::js_glue) fn thrown<J: Js>(js: J, fault: &J::Value) -> JsResult<J> {
    let fields = js.object()?;
    js.copy_except(&fields, fault, &["kind"])?;
    Ok(fields)
}

/// The same fault as a receipt of another kind.
pub(super) fn relabel<J: Js>(js: J, fault: &J::Value, kind: &str) -> JsResult<J> {
    let receipt = named(js, kind)?;
    js.copy_except(&receipt, fault, &["kind"])?;
    Ok(receipt)
}

/// The answer of a review whose callback threw.
pub(in crate::js_glue) fn refusal<J: Js>(js: J, fault: &J::Value) -> JsResult<J> {
    relabel(js, fault, "throw")
}

/// Did the callback of this review throw?
pub(in crate::js_glue) fn refused<J: Js>(js: J, review: &J::Value) -> JsResult<J, bool> {
    matches(js, review, "kind", "throw")
}

/// Does this fault end the run?
pub(in crate::js_glue) fn fatal<J: Js>(js: J, fault: &J::Value) -> JsResult<J, bool> {
    matches(js, fault, "disposition", "fatal")
}

/// Record a value that a policy callback threw.
pub(super) fn failure<J: Js>(js: J, owner: &J::Value, cause: J::Value) -> JsResult<J> {
    let fault = js.call_static(&js.get_static(owner, "cap")?, "fault", &[cause])?;
    relabel(js, &fault, "failure")
}
