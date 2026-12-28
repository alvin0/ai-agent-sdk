//! Finalized-answer restoration.

use super::{Js, JsResult, blank, optional};
use crate::{
    execution::finalization::{FinalizedAnswerAction, finalized_answer_action},
    js_glue::promise::{Scope, promise},
};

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
