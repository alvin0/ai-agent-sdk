use super::{Js, JsResult, overlay};
use crate::js_glue::agent::close_iterator;
use crate::js_glue::{
    callback::{call_void, callback_with},
    promise::{Scope, promise},
};

pub(super) fn maintenance<J: Js>(js: J, emit: J::Value, root: J::Value, hooks: J::Value) -> JsResult<J> {
    let data = js.record(&[
        ("emit", emit),
        ("root", root),
        ("hooks", hooks),
        ("spans", js.new_instance("Map", &[])?),
    ])?;
    callback_with(js, &data, |js, data, args| {
        let event = args.first().cloned().unwrap_or_else(|| js.undefined());
        promise(js, move |scope| async move {
            let state = Maintenance {
                js,
                emit: js.get(&data, "emit")?,
                root: js.get(&data, "root")?,
                hooks: js.get(&data, "hooks")?,
                spans: js.get(&data, "spans")?,
            };
            if js.equal(&js.get(&event, "type")?, &js.string("compaction-start")) {
                state.start(&scope, event).await
            } else {
                state.end(&scope, event).await
            }
        })
    })
}

struct Maintenance<J: Js> {
    js: J,
    emit: J::Value,
    root: J::Value,
    hooks: J::Value,
    spans: J::Value,
}

impl<J: Js> Maintenance<J> {
    async fn start(&self, scope: &Scope<J>, event: J::Value) -> JsResult<J> {
        let js = self.js;
        let trace = js.record(&[
            ("traceId", js.get(&self.root, "traceId")?),
            ("spanId", js.call(&self.hooks, "createSpanId", &[])?),
            ("parentSpanId", js.get(&self.root, "spanId")?),
        ])?;
        js.call(&self.spans, "set", &[js.get(&event, "compactionId")?, trace.clone()])?;
        let started = js.record(&[
            ("type", js.string("span-start")),
            ("trace", trace.clone()),
            ("at", js.call(&self.hooks, "now", &[])?),
            ("name", concat(js, "compact ", js.get(&event, "trigger")?)?),
            ("kind", js.string("compact")),
            (
                "attributes",
                js.record(&[
                    ("gen_ai.operation.name", js.string("compact")),
                    ("gen_ai.compaction.id", js.get(&event, "compactionId")?),
                    ("gen_ai.compaction.trigger", js.get(&event, "trigger")?),
                    ("gen_ai.input.tokens.estimated", js.get(&event, "estimatedInputTokens")?),
                ])?,
            ),
        ])?;
        self.publish(scope, started).await?;
        self.publish(scope, overlay(js, event, &[("trace", trace)])?).await
    }

    async fn end(&self, scope: &Scope<J>, event: J::Value) -> JsResult<J> {
        let js = self.js;
        let trace = js.call(&self.spans, "get", &[js.get(&event, "compactionId")?])?;
        let trace = if js.nullish(&trace) { self.root.clone() } else { trace };
        self.publish(scope, overlay(js, event.clone(), &[("trace", trace.clone())])?)
            .await?;
        let at = js.call(&self.hooks, "now", &[])?;
        let completed = js.equal(&js.get(&event, "status")?, &js.string("completed"));
        let output = js.record(&[
            ("shadowedSeqs", js.get(&event, "shadowedSeqs")?),
            ("estimatedTokensBefore", js.get(&event, "estimatedTokensBefore")?),
            ("estimatedTokensAfter", js.get(&event, "estimatedTokensAfter")?),
        ])?;
        for field in ["thresholdTokens", "estimatedNonCompactableTokens", "backoffReason"] {
            copy_if_defined(js, &output, &event, field)?;
        }
        let ended = js.record(&[
            ("type", js.string("span-end")),
            ("trace", trace),
            ("at", at),
            ("status", js.string(if completed { "success" } else { "error" })),
            ("output", output),
        ])?;
        copy_if_defined(js, &ended, &event, "usage")?;
        if !js.is_undefined(&js.get(&event, "error")?) {
            js.define(
                &ended,
                "error",
                &js.record(&[
                    ("type", js.string("CompactionError")),
                    ("message", js.get(&event, "error")?),
                ])?,
            )?;
        }
        self.publish(scope, ended).await?;
        js.call(&self.spans, "delete", &[js.get(&event, "compactionId")?])?;
        Ok(js.undefined())
    }

    async fn publish(&self, scope: &Scope<J>, event: J::Value) -> JsResult<J> {
        let js = self.js;
        call_void(js, scope, "emit", || js.invoke(&self.emit, &js.undefined(), &[event])).await?;
        Ok(self.js.undefined())
    }
}

fn copy_if_defined<J: Js>(js: J, target: &J::Value, source: &J::Value, field: &str) -> JsResult<J, ()> {
    if !js.is_undefined(&js.get(source, field)?) {
        js.define(target, field, &js.get(source, field)?)?;
    }
    Ok(())
}

fn concat<J: Js>(js: J, prefix: &str, value: J::Value) -> JsResult<J> {
    js.call(&js.string(prefix), "concat", &[value])
}

pub(super) fn assistant<J: Js>(js: J, round: J::Value, emit: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let message = js.get(&round, "message")?;
        if js.is_undefined(&message) {
            return Ok(js.undefined());
        }
        let id = js.function(move |[call, _, _]| js.get(&call, "callId"))?;
        let ids = js.call(&js.get(&round, "calls")?, "map", &[id])?;
        let ids = js.call(&js.global_value("Object")?, "freeze", &[ids])?;
        let blocks = js.get(&message, "content")?;
        let key = js.get(&js.global_value("Symbol")?, "iterator")?;
        let iterator = js.invoke(
            &js.call(&js.global_value("Reflect")?, "get", &[blocks.clone(), key])?,
            &blocks,
            &[],
        )?;
        AssistantOutput {
            js,
            round: &round,
            message: &message,
            ids: &ids,
        }
        .emit(&scope, &iterator, &emit)
        .await
    })
}

struct AssistantOutput<'a, J: Js> {
    js: J,
    round: &'a J::Value,
    message: &'a J::Value,
    ids: &'a J::Value,
}

impl<J: Js> AssistantOutput<'_, J> {
    async fn emit(&self, scope: &Scope<J>, iterator: &J::Value, emit: &J::Value) -> JsResult<J> {
        let js = self.js;
        let next = js.get(iterator, "next")?;
        loop {
            let step = js.invoke(&next, iterator, &[])?;
            if js.truthy(&js.get(&step, "done")?) {
                return Ok(js.undefined());
            }
            let block = js.get(&step, "value")?;
            let result = match self.event(block) {
                Ok(Some(event)) => call_void(js, scope, "emit", || js.invoke(emit, &js.undefined(), &[event])).await,
                Ok(None) => Ok(()),
                Err(error) => Err(error),
            };
            if let Err(error) = result {
                close_iterator(js, iterator);
                return Err(error);
            }
        }
    }

    fn event(&self, block: J::Value) -> JsResult<J, Option<J::Value>> {
        let Self {
            js,
            round,
            message,
            ids,
        } = *self;
        let Some(kind) = assistant_event_type(js, &block)? else {
            return Ok(None);
        };
        let event = js.record(&[
            ("type", js.string(kind)),
            ("trace", js.get(round, "trace")?),
            ("messageId", js.get(message, "id")?),
        ])?;
        if kind == "assistant-native-tool" {
            js.define(&event, "call", &block)?;
            return Ok(Some(event));
        }
        js.define(&event, "text", &js.get(&block, "text")?)?;
        if kind == "assistant-text" {
            js.define(&event, "phase", &assistant_phase(js, round, &block)?)?;
        } else {
            let kind = js.get(&block, "kind")?;
            js.define(
                &event,
                "reasoningKind",
                &if js.nullish(&kind) { js.string("unknown") } else { kind },
            )?;
        }
        js.define(&event, "timing", &js.get(round, "timing")?)?;
        js.define(&event, "toolCallIds", ids)?;
        js.define(&event, "afterToolCallIds", &js.get(round, "afterToolCallIds")?)?;
        Ok(Some(event))
    }
}

fn assistant_event_type<J: Js>(js: J, block: &J::Value) -> JsResult<J, Option<&'static str>> {
    let is_type = |kind| -> JsResult<J, bool> { Ok(js.equal(&js.get(block, "type")?, &js.string(kind))) };
    let nonempty = || -> JsResult<J, bool> {
        let length = js.get(&js.get(block, "text")?, "length")?;
        Ok(js.numeric(&length).is_some_and(|length| length > 0.0))
    };
    Ok(if is_type("text")? && nonempty()? {
        Some("assistant-text")
    } else if is_type("reasoning")? && nonempty()? {
        Some("assistant-reasoning")
    } else if is_type("native-tool-call")? {
        Some("assistant-native-tool")
    } else {
        None
    })
}

fn assistant_phase<J: Js>(js: J, round: &J::Value, block: &J::Value) -> JsResult<J> {
    let phase = js.get(block, "phase")?;
    if !js.nullish(&phase) {
        return Ok(phase);
    }
    let calls = js.get(&js.get(round, "calls")?, "length")?;
    let calls = js.numeric(&calls).unwrap_or_default();
    Ok(js.string(if calls > 0.0 { "commentary" } else { "final-answer" }))
}
