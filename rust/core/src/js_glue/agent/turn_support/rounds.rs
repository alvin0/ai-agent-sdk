//! Round phase, usage stops, round commits and finalized-answer restoration.

use super::{Js, JsResult, blank, optional, or};
use crate::{
    execution::finalization::{FinalizedAnswerAction, finalized_answer_action},
    js_glue::promise::{Scope, promise},
};

pub(super) fn phase<J: Js>(js: J, options: &J::Value, dedicated: &J::Value) -> JsResult<J> {
    if js.truthy(dedicated) {
        return Ok(js.string("process"));
    }
    let format = js.get(options, "outputFormat")?;
    let json = js.equal(&optional(js, &format, "type")?, &js.string("json_schema"));
    Ok(js.string(if json { "final" } else { "standard" }))
}

/// A mandatory accounting stop first, then a round's own usage failures.
pub(super) fn usage_stop<J: Js>(js: J, options: &J::Value, round: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let mandatory = js.call(hooks, "accountingUsageStop", &[js.get(options, "accounting")?])?;
    if !js.is_undefined(&mandatory) {
        return Ok(mandatory);
    }
    if js.truthy(&js.get(round, "usageRequired")?) {
        let failure = js.record(&[
            (
                "message",
                js.string("provider usage is required by the configured run policy"),
            ),
            ("code", js.string("USAGE_REQUIRED")),
        ])?;
        return js.record(&[("kind", js.string("error")), ("failure", failure)]);
    }
    if js.truthy(&js.get(round, "usageUnavailable")?) {
        let report = js.get(round, "report")?;
        let id = or(js, optional(js, &report, "modelCallId")?, js.string("unknown"));
        return js.record(&[("kind", js.string("usage-unavailable")), ("modelCallId", id)]);
    }
    Ok(js.undefined())
}

fn finish_kind<J: Js>(js: J, round: &J::Value) -> JsResult<J, Option<String>> {
    Ok(js.text(&js.get(&js.get(round, "finish")?, "kind")?))
}

/// Record and emit a round's assistant message; failed reasoning keeps an earlier answer.
pub(super) fn commit<J: Js>(js: J, ctx: J::Value, round: J::Value, hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        commit_round(js, &scope, [ctx, round, hooks]).await
    })
}

async fn commit_round<J: Js>(js: J, scope: &Scope<J>, [ctx, round, hooks]: [J::Value; 3]) -> JsResult<J> {
    if js.is_undefined(&js.get(&round, "message")?) {
        let stopped = finish_kind(js, &round)?.as_deref() == Some("stop");
        return if stopped {
            Ok(js.string(""))
        } else {
            js.get(&ctx, "text")
        };
    }
    let history = js.get(&js.get(&ctx, "options")?, "history")?;
    js.call(&hooks, "recordAssistant", &[history, assistant_entry(js, &round)?])?;
    let event = js.record(&[
        ("type", js.string("assistant-message")),
        ("message", js.get(&round, "message")?),
        ("trace", js.get(&round, "trace")?),
    ])?;
    scope.wait_result(js.call(&ctx, "emit", &[event])).await?;
    let emitted = js.call(&hooks, "emitAssistantContent", &[round.clone(), js.get(&ctx, "emit")?]);
    scope.wait_result(emitted).await?;
    let content = js.get(&js.get(&round, "message")?, "content")?;
    let text = js.call(&hooks, "textOf", &[content])?;
    let failed = matches!(finish_kind(js, &round)?.as_deref(), Some("error" | "aborted"));
    if !failed || !blank(&js.text(&text).unwrap_or_default()) {
        return Ok(text);
    }
    js.get(&ctx, "text")
}

fn assistant_entry<J: Js>(js: J, round: &J::Value) -> JsResult<J> {
    let entry = js.record(&[("kind", js.string("assistant")), ("message", js.get(round, "message")?)])?;
    if finish_kind(js, round)?.as_deref() == Some("aborted") {
        js.define(&entry, "interrupted", &js.boolean(true))?;
    }
    let usage = js.get(round, "usage")?;
    if !js.is_undefined(&usage) {
        js.define(&entry, "usage", &usage)?;
    }
    Ok(entry)
}

/// Keep a confirmed finalized answer, otherwise restore the forced one.
pub(super) fn preserve<J: Js>(js: J, ctx: J::Value, hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let confirmed = confirm(js, &ctx)?;
        if !confirmed {
            restore(js, &scope, &ctx, &hooks).await?;
        }
        let text = js.get(&ctx, if confirmed { "text" } else { "forcedText" })?;
        let reason = js.get(&ctx, "reason")?;
        let aborted = js.text(&js.get(&reason, "kind")?).as_deref() == Some("aborted");
        let reason = if aborted {
            reason
        } else {
            js.get(&ctx, "finalizeOrigin")?
        };
        js.record(&[("text", text), ("reason", reason)])
    })
}

fn confirm<J: Js>(js: J, ctx: &J::Value) -> JsResult<J, bool> {
    let reason = js.get(ctx, "reason")?;
    let completed = js.text(&js.get(&reason, "kind")?).as_deref() == Some("completed");
    let visible = completed && !blank(&js.text(&js.get(ctx, "text")?).unwrap_or_default());
    let facts = u8::from(completed) | u8::from(visible) << 1;
    if action(js, facts)? != FinalizedAnswerAction::Ask {
        return Ok(false);
    }
    let finalize = js.get(&js.get(ctx, "options")?, "finalize")?;
    let confirmed = !js.nullish(&finalize) && js.equal(&js.call(&finalize, "confirmed", &[])?, &js.boolean(true));
    Ok(action(js, facts | 4 | u8::from(confirmed) << 3)? == FinalizedAnswerAction::Keep)
}

fn action<J: Js>(js: J, facts: u8) -> JsResult<J, FinalizedAnswerAction> {
    finalized_answer_action(f64::from(facts)).map_err(|error| js.error("TypeError", &error.to_string()))
}

async fn restore<J: Js>(js: J, scope: &Scope<J>, ctx: &J::Value, hooks: &J::Value) -> JsResult<J, ()> {
    let history = js.get(&js.get(ctx, "options")?, "history")?;
    let last = last_assistant(js, &js.call(&history, "messages", &[])?)?;
    let forced = js.get(ctx, "forcedMessage")?;
    if js.is_undefined(&forced) || js.equal(&optional(js, &last, "id")?, &js.get(&forced, "id")?) {
        return Ok(());
    }
    let input = js.record(&[
        ("role", js.string("assistant")),
        ("content", js.get(&forced, "content")?),
        ("source", js.get(&forced, "source")?),
    ])?;
    let restored = js.call(hooks, "createMessage", &[input])?;
    let start = js.get(ctx, "finalizePromptSeq")?;
    let start = if js.nullish(&start) {
        f64::INFINITY
    } else {
        js.numeric(&start).unwrap_or(f64::NAN)
    };
    let superseded = superseded(js, &js.call(&history, "surface", &[])?, start)?;
    let entry = js.record(&[("kind", js.string("assistant")), ("message", restored.clone())])?;
    js.call(&history, "append", &[entry, replacement(js, &superseded)?])?;
    let event = js.record(&[
        ("type", js.string("assistant-message")),
        ("message", restored),
        ("trace", js.get(ctx, "root")?),
    ])?;
    scope.wait_result(js.call(ctx, "emit", &[event])).await?;
    Ok(())
}

/// `messages.findLast(message => message.role === 'assistant')`.
fn last_assistant<J: Js>(js: J, messages: &J::Value) -> JsResult<J> {
    let mut index = js.numeric(&js.get(messages, "length")?).unwrap_or(0.0);
    while index >= 1.0 {
        index -= 1.0;
        let message = js.get(messages, &index.to_string())?;
        if js.text(&js.get(&message, "role")?).as_deref() == Some("assistant") {
            return Ok(message);
        }
    }
    Ok(js.undefined())
}

/// Sequence numbers of non-user nodes the forced answer's window superseded.
fn superseded<J: Js>(js: J, surface: &J::Value, start: f64) -> JsResult<J, Vec<f64>> {
    let mut seqs = Vec::new();
    for node in js.elements(surface)? {
        let seq = js.numeric(&js.get(&node, "seq")?).unwrap_or(f64::NAN);
        if seq <= start || seq.is_nan() {
            continue;
        }
        let source = js.get(&js.get(&node, "message")?, "source")?;
        if js.text(&js.get(&source, "kind")?).as_deref() != Some("user") {
            seqs.push(seq);
        }
    }
    Ok(seqs)
}

fn replacement<J: Js>(js: J, seqs: &[f64]) -> JsResult<J> {
    if seqs.is_empty() {
        return Ok(js.undefined());
    }
    let from = seqs.iter().copied().fold(f64::INFINITY, f64::min);
    let to = seqs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let targets = seqs.iter().map(|seq| js.number(*seq)).collect::<Vec<_>>();
    js.record(&[
        ("op", js.string("replace")),
        ("from", js.number(from)),
        ("to", js.number(to)),
        ("targets", js.array(&targets)?),
    ])
}
