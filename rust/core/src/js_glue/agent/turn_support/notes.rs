//! History notes and span events a turn writes around its rounds.

use super::{Js, JsResult, append_note, argument, optional, or, string, user_note};
use crate::js_glue::{callback::callback_with, promise::promise};

fn display<J: Js>(js: J, value: J::Value) -> JsResult<J, String> {
    Ok(js.text(&string(js, value)?).unwrap_or_default())
}

/// A reused tool-call id was dropped; tell the model why.
pub(super) fn duplicate_ids<J: Js>(js: J, options: &J::Value, ids: &J::Value, hooks: &J::Value) -> JsResult<J> {
    if js.is_undefined(ids) {
        return Ok(js.undefined());
    }
    let mut quoted = Vec::new();
    for id in js.elements(ids)? {
        quoted.push(display(js, id)?);
    }
    let text = crate::agent_loop::round::duplicate_call_notice(quoted.iter().map(String::as_str));
    append_note(js, options, hooks, ("tool-loop-duplicate-guard", &text))?;
    Ok(js.undefined())
}

/// Without a hard cycle limit, the reminder repeats at each multiple of its threshold.
pub(super) fn tool_cycle<J: Js>(js: J, [options, cycle, warning_at]: [J::Value; 3], hooks: &J::Value) -> JsResult<J> {
    if js.is_undefined(&cycle) {
        return Ok(js.undefined());
    }
    let repetitions = js.get(&cycle, "repetitions")?;
    let due = match (js.numeric(&repetitions), js.numeric(&warning_at)) {
        (Some(count), Some(every)) => count % every == 0.0,
        _ => false,
    };
    if !due {
        return Ok(js.undefined());
    }
    let text = format!(
        "Tool-use pattern repeated {} times across {} step(s). Reassess the approach and identify concrete new \
         evidence before continuing.",
        display(js, repetitions)?,
        display(js, js.get(&cycle, "period")?)?
    );
    append_note(js, &options, hooks, ("tool-loop-cycle-guard", &text))?;
    Ok(js.undefined())
}

/// Emit the turn's `invoke_agent` span start.
pub(super) fn span_start<J: Js>(js: J, [options, emit, root, started]: [J::Value; 4]) -> JsResult<J> {
    promise(js, move |scope| async move {
        let event = span_event(js, &options, root, started)?;
        scope.wait_result(js.invoke(&emit, &js.undefined(), &[event])).await?;
        Ok(js.undefined())
    })
}

fn span_event<J: Js>(js: J, options: &J::Value, root: J::Value, started: J::Value) -> JsResult<J> {
    let trace = js.get(options, "trace")?;
    let agent = or(js, optional(js, &trace, "agentId")?, js.string("agent"));
    let name = format!("invoke_agent {}", display(js, agent.clone())?);
    let agent_name = or(js, optional(js, &trace, "agentName")?, agent.clone());
    let attributes = js.record(&[
        ("gen_ai.operation.name", js.string("invoke_agent")),
        ("gen_ai.agent.id", agent),
        ("gen_ai.agent.name", agent_name),
        ("gen_ai.request.model", js.get(&js.get(options, "config")?, "model")?),
    ])?;
    let conversation = optional(js, &trace, "conversationId")?;
    if !js.is_undefined(&conversation) {
        js.define(&attributes, "gen_ai.conversation.id", &conversation)?;
    }
    js.record(&[
        ("type", js.string("span-start")),
        ("trace", root),
        ("at", started),
        ("name", js.string(&name)),
        ("kind", js.string("invoke_agent")),
        ("attributes", attributes),
    ])
}

/// An aborted turn leaves a marker so the next turn answers the new message.
pub(super) fn interruption<J: Js>(js: J, options: &J::Value, outcome: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let kind = js.get(&js.get(outcome, "reason")?, "kind")?;
    if js.text(&kind).as_deref() == Some("aborted") {
        let text = "The previous request was interrupted before it finished. Use the next message to determine \
                    what to do next.";
        append_note(js, options, hooks, ("turn-interrupted", text))?;
    }
    Ok(js.undefined())
}

/// Budget notices replace their predecessor when it is still on the surface.
pub(super) fn notice_appender<J: Js>(js: J, options: J::Value, hooks: J::Value) -> JsResult<J> {
    let state = js.record(&[("options", options), ("hooks", hooks), ("seq", js.undefined())])?;
    callback_with(js, &state, |js, state, args| {
        append_notice(js, &state, argument(js, args, 0))?;
        Ok(js.undefined())
    })
}

fn append_notice<J: Js>(js: J, state: &J::Value, text: J::Value) -> JsResult<J, ()> {
    let hooks = js.get(state, "hooks")?;
    let note = user_note(js, &hooks, js.string("tool-loop-budget-guard"), text)?;
    let message = js.get(&note, "message")?;
    let previous = js.get(state, "seq")?;
    let options = js.get(state, "options")?;
    if !js.is_undefined(&previous) {
        // Compaction can shadow the earlier notice; a rejected replace costs a reminder, never the turn.
        match replace_notice(js, &options, &message, previous) {
            Ok(seq) => return js.set(state, "seq", &seq),
            Err(error) => {
                js.caught(error)?;
                js.set(state, "seq", &js.undefined())?;
            }
        }
    }
    let history = js.get(&options, "history")?;
    let entry = js.record(&[("kind", js.string("user")), ("message", message)])?;
    let seq = js.get(&js.call(&history, "append", &[entry])?, "seq")?;
    js.set(state, "seq", &seq)
}

fn replace_notice<J: Js>(js: J, options: &J::Value, message: &J::Value, previous: J::Value) -> JsResult<J> {
    let history = js.get(options, "history")?;
    let entry = js.record(&[("kind", js.string("user")), ("message", message.clone())])?;
    let surface = js.record(&[
        ("op", js.string("replace")),
        ("from", previous.clone()),
        ("to", previous.clone()),
        ("targets", js.array(&[previous])?),
    ])?;
    js.get(&js.call(&history, "append", &[entry, surface])?, "seq")
}

/// The context-section runtime for a turn, or undefined without sections.
pub(super) fn context_sections<J: Js>(js: J, options: J::Value, signal: J::Value, hooks: J::Value) -> JsResult<J> {
    let sections = js.get(&options, "contextSections")?;
    if js.is_undefined(&sections) || js.numeric(&js.get(&sections, "length")?) == Some(0.0) {
        return Ok(js.undefined());
    }
    let init = js.record(&[("sections", sections), ("history", js.get(&options, "history")?)])?;
    let logger = js.get(&options, "logger")?;
    if !js.is_undefined(&logger) {
        js.define(&init, "logger", &logger)?;
    }
    let data = js.record(&[
        ("options", options.clone()),
        ("signal", signal),
        ("hooks", hooks.clone()),
    ])?;
    let guard = callback_with(js, &data, |js, data, args| {
        let scope = js.record(&[("name", argument(js, args, 1))])?;
        let input = [
            argument(js, args, 0),
            js.get(&data, "options")?,
            js.get(&data, "signal")?,
            scope,
        ];
        js.call(&js.get(&data, "hooks")?, "runHook", &input)
    })?;
    js.define(&init, "guard", &guard)?;
    let trace = js.get(&options, "trace")?;
    let scope = js.record(&[
        ("agentId", optional(js, &trace, "agentId")?),
        ("conversationId", optional(js, &trace, "conversationId")?),
    ])?;
    js.define(&init, "scope", &scope)?;
    js.construct(&js.get(&hooks, "ContextSectionRuntime")?, &[init])
}
