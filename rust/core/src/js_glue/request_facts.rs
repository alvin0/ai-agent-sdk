//! Rules that turn caller options into the facts of a model request.
use super::{Js, JsResult, Type};

/// A request leaves out an empty system text.
pub(super) fn system<J: Js>(js: J, text: &J::Value) -> J::Value {
    if js.truthy(text) { text.clone() } else { js.undefined() }
}

/// A request leaves out an empty tool list.
pub(super) fn tools<J: Js>(js: J, list: &J::Value) -> JsResult<J> {
    Ok(if filled(js, list)? {
        list.clone()
    } else {
        js.undefined()
    })
}

fn filled<J: Js>(js: J, list: &J::Value) -> JsResult<J, bool> {
    Ok(js.truthy(&js.opt_get_static(list, "length")?))
}

/// The tool facts of a run start. A fact that is off stays undefined.
pub(super) fn tool_flags<J: Js>(
    js: J,
    [definition, invocation]: [&J::Value; 2],
) -> JsResult<J, [(&'static str, J::Value); 3]> {
    let choice = js.get_static(definition, "toolChoice")?;
    let native = js.get_static(definition, "nativeTools")?;
    let native = filled(js, &native)?;
    let validate = js.get_static(invocation, "validateOutput")?;
    Ok([
        ("toolsDisabled", on(js, js.equal(&choice, &js.string("none")))),
        ("nativeTools", on(js, native)),
        ("validateOutput", on(js, !js.is_undefined(&validate))),
    ])
}

pub(super) fn structured<J: Js>(js: J, format: &J::Value) -> JsResult<J> {
    let kind = js.opt_get_static(format, "type")?;
    Ok(on(js, js.equal(&kind, &js.string("json_schema"))))
}

fn on<J: Js>(js: J, fact: bool) -> J::Value {
    if fact { js.boolean(true) } else { js.undefined() }
}

const GUARDS: [(&str, &str); 7] = [
    ("consecutiveToolErrorWarningAt", "errorWarning"),
    ("repeatToolWarningAt", "repeatWarning"),
    ("toolCycleWarningAt", "cycleWarning"),
    ("maxToolCycleLength", "maximumCycleLength"),
    ("maxConsecutiveToolErrors", "errors"),
    ("repeatToolLimit", "repeats"),
    ("toolCycleLimit", "cycles"),
];

/// The guard thresholds of a session. A limit of "auto" keeps the default.
pub(super) fn guards<J: Js>(js: J, limits: &J::Value) -> JsResult<J> {
    let values = js.read_slots(limits, GUARDS.map(|(key, _)| key))?;
    let auto = js.string("auto");
    let fields: Vec<_> = GUARDS
        .into_iter()
        .zip(values)
        .enumerate()
        .map(|(index, ((_, name), value))| {
            let kept = index < 4 || !js.equal(&value, &auto);
            (name, if kept { value } else { js.undefined() })
        })
        .collect();
    js.record_static(&fields)
}

/// The run slots that a session's options and limits decide. The caller's
/// options come first, because a getter there can throw.
pub(super) fn owner_slots<J: Js>(js: J, owner: &J::Value) -> JsResult<J, [(&'static str, J::Value); 9]> {
    let options = js.get_static(owner, "options")?;
    let [approvals, spill, usage, render, ledger] = js.read_slots(
        &options,
        [
            "approvals",
            "spillStore",
            "usagePolicy",
            "toolErrorRendering",
            "ledgerLimits",
        ],
    )?;
    let limits = js.get_static(owner, "runtimeLimits")?;
    let [duration, tokens, tools, model, events, bytes] = js.read_slots(
        &limits,
        [
            "maxTurnDurationMs",
            "maxTotalTokens",
            "toolTeardownTimeoutMs",
            "teardownTimeoutMs",
            "maxModelStreamEvents",
            "maxModelResponseBytes",
        ],
    )?;
    let number = |value| js.boolean(js.type_of(value) == Type::Number);
    let report = js.type_of(&tokens) == Type::Number || !js.nullish(&ledger);
    let callable = js.type_of(&render) == Type::Function;
    let exact = !js.is_undefined(&events) || !js.is_undefined(&bytes);
    Ok([
        ("approvals", approvals),
        ("spillStore", spill),
        ("usagePolicy", usage),
        ("renderToolError", if callable { render } else { js.undefined() }),
        ("workTime", number(&duration)),
        ("requiresReport", js.boolean(report)),
        ("toolTeardownMs", tools),
        ("modelTeardownMs", model),
        ("exactStreamLimit", js.boolean(exact)),
    ])
}
