//! Turn-loop helpers: history notes, round commits, tool progress and dispatch.

mod dispatch;
mod notes;
mod progress;
mod rounds;

use super::{Js, JsResult};

/// Turn helpers reached through `agentGlue('turnSupport', [operation, ...args], hooks)`.
pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let operation = js.text(&js.get(args, "0")?).unwrap_or_default();
    let [a, b, c, d] = slots(js, args)?;
    match operation.as_str() {
        "duplicateIds" => notes::duplicate_ids(js, &a, &b, &hooks),
        "toolCycle" => notes::tool_cycle(js, [a, b, c], &hooks),
        "spanStart" => notes::span_start(js, [a, b, c, d]),
        "interruption" => notes::interruption(js, &a, &b, &hooks),
        "noticeAppender" => notes::notice_appender(js, a, hooks),
        "contextSections" => notes::context_sections(js, a, b, hooks),
        "roundPhase" => rounds::phase(js, &a, &b),
        "usageStop" => rounds::usage_stop(js, &a, &b, &hooks),
        "commit" => rounds::commit(js, a, b, hooks),
        "preserve" => rounds::preserve(js, a, hooks),
        "toolProgress" => progress::record(js, [a, b, c, d], hooks),
        "exhaustion" => progress::exhaustion(js, a, hooks),
        "dispatchTools" => dispatch::tools(js, [a, b, c, d], hooks),
        _ => Err(js.error("TypeError", "Unknown turn support operation")),
    }
}

fn slots<J: Js>(js: J, args: &J::Value) -> JsResult<J, [J::Value; 4]> {
    Ok([
        js.get(args, "1")?,
        js.get(args, "2")?,
        js.get(args, "3")?,
        js.get(args, "4")?,
    ])
}

pub(super) fn argument<J: Js>(js: J, args: &[J::Value], index: usize) -> J::Value {
    args.get(index).cloned().unwrap_or_else(|| js.undefined())
}

/// `String(value)` as a JavaScript string.
fn string<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.global_call("String", &[value])
}

/// `value ?? fallback`.
fn or<J: Js>(js: J, value: J::Value, fallback: J::Value) -> J::Value {
    if js.nullish(&value) { fallback } else { value }
}

/// `target?.key`.
fn optional<J: Js>(js: J, target: &J::Value, key: &str) -> JsResult<J> {
    if js.nullish(target) {
        Ok(js.undefined())
    } else {
        js.get(target, key)
    }
}

/// `text.trim() === ''` with JavaScript's whitespace set.
pub(super) fn blank(text: &str) -> bool {
    text.chars()
        .all(|unit| unit == '\u{feff}' || (unit.is_whitespace() && unit != '\u{85}'))
}

/// A user history entry carrying one app-produced text block.
fn user_note<J: Js>(js: J, hooks: &J::Value, producer: J::Value, text: J::Value) -> JsResult<J> {
    let source = js.record(&[("kind", js.string("app")), ("producer", producer)])?;
    let block = js.record(&[("type", js.string("text")), ("text", text)])?;
    let input = js.record(&[("source", source), ("content", js.array(&[block])?)])?;
    let message = js.call(hooks, "createUserMessage", &[input])?;
    js.record(&[("kind", js.string("user")), ("message", message)])
}

/// `options.history.append(note)` for one app-produced text block.
fn append_note<J: Js>(js: J, options: &J::Value, hooks: &J::Value, (producer, text): (&str, &str)) -> JsResult<J, ()> {
    let history = js.get(options, "history")?;
    let append = js.get(&history, "append")?;
    let note = user_note(js, hooks, js.string(producer), js.string(text))?;
    js.invoke(&append, &history, &[note])?;
    Ok(())
}
