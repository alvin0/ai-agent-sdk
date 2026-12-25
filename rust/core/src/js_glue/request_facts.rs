//! Rules that turn caller options into the facts of a model request.
use super::{Js, JsResult};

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
) -> JsResult<J, [(&'static str, bool); 3]> {
    let choice = js.get_static(definition, "toolChoice")?;
    let native = js.get_static(definition, "nativeTools")?;
    let native = filled(js, &native)?;
    let validate = js.get_static(invocation, "validateOutput")?;
    Ok([
        ("toolsDisabled", js.equal(&choice, &js.string("none"))),
        ("nativeTools", native),
        ("validateOutput", !js.is_undefined(&validate)),
    ])
}

pub(super) fn structured<J: Js>(js: J, format: &J::Value) -> JsResult<J, bool> {
    let kind = js.opt_get_static(format, "type")?;
    Ok(js.equal(&kind, &js.string("json_schema")))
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

/// The rules that the options and limits of a session switch on. Each letter is
/// the kind of one value: the renderer, the turn time, the token limit, the
/// ledger, the stream events and the response bytes. "-" is null.
fn rules(kinds: &str) -> u32 {
    let mut kinds = kinds.chars();
    let mut next = || kinds.next().unwrap_or('u');
    let [render, duration, tokens, ledger, events, bytes] = std::array::from_fn(|_| next());
    let flags = [
        render == 'f',
        duration == 'n',
        tokens == 'n' || !matches!(ledger, 'u' | '-'),
        events != 'u' || bytes != 'u',
    ];
    flags.iter().rev().fold(0, |bits, &flag| bits * 2 + u32::from(flag))
}

/// The host copies the slots and asks once which rules apply.
pub(super) fn owner_rules<J: Js>(js: J) -> JsResult<J> {
    js.entry("session.rules", |js, [kinds, ..]| {
        Ok(js.number(f64::from(rules(&js.text(&kinds).unwrap_or_default()))))
    })
}

#[cfg(test)]
mod tests {
    use super::rules;

    #[test]
    fn the_kinds_of_the_options_decide_the_rules_of_a_run() {
        assert_eq!(rules("uuuuuu"), 0);
        assert_eq!(rules("fuuuuu"), 1);
        assert_eq!(rules("ouuuuu"), 0);
        assert_eq!(rules("unuuuu"), 2);
        assert_eq!(rules("u-u-uu"), 0);
        assert_eq!(rules("uunuuu"), 4);
        assert_eq!(rules("uuuouu"), 4);
        // An explicit null is a limit that the caller set.
        assert_eq!(rules("uuuu-u"), 8);
        assert_eq!(rules("fnnonn"), 15);
    }
}
