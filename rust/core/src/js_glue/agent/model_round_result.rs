mod assembly;
mod delivery;
mod projection;

use super::{Js, JsResult, overlay};
use crate::js_glue::promise::{Scope, promise};

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let method = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let first = js.get(&args, "1")?;
    let second = js.get(&args, "2")?;
    let round = RoundResult { js, hooks };
    match method.as_str() {
        "resolve" => round.resolve(first, second, js.get(&args, "3")?),
        "finish" => promise(js, |scope| async move { round.finish(&scope, first, second).await }),
        _ => Err(js.error("TypeError", "Unknown model round result command")),
    }
}

struct RoundResult<J: Js> {
    js: J,
    hooks: J::Value,
}

impl<J: Js> RoundResult<J> {
    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.hooks, key, args)
    }

    fn is(&self, value: &J::Value, tag: &str) -> JsResult<J, bool> {
        Ok(self.js.equal(&self.js.get(value, "type")?, &self.js.string(tag)))
    }

    fn has_any(&self, blocks: &J::Value, tag: &str) -> JsResult<J, bool> {
        let js = self.js;
        let tag = js.string(tag);
        let callback = js.function(move |[block, _, _]| Ok(js.boolean(js.equal(&js.get(&block, "type")?, &tag))))?;
        Ok(js.truthy(&js.call(blocks, "some", &[callback])?))
    }

    fn has_items(&self, value: &J::Value) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.js.get(value, "length")?))
    }

    fn tag(&self, value: &J::Value, key: &str) -> JsResult<J, String> {
        Ok(self.js.text(&self.js.get(value, key)?).unwrap_or_default())
    }

    fn optional(&self, target: &J::Value, key: &str, value: J::Value) -> JsResult<J, ()> {
        if !self.js.is_undefined(&value) {
            self.js.set(target, key, &value)?;
        }
        Ok(())
    }

    fn failure(&self, code: J::Value, message: J::Value) -> JsResult<J> {
        self.js.record(&[("message", message), ("code", code)])
    }

    fn resolve(&self, provider: J::Value, invalid: J::Value, stripped: J::Value) -> JsResult<J> {
        let js = self.js;
        let input = js.record(&[
            ("kind", js.get(&provider, "kind")?),
            ("invalid", js.boolean(!js.is_undefined(&invalid))),
            ("stripped", stripped),
        ])?;
        let action = self.hook("agentPolicy", &[js.string("turnRoundFinish"), input])?;
        match js.text(&action).as_deref() {
            Some("invalid") => js.record(&[("kind", js.string("error")), ("failure", invalid)]),
            Some("stop") => js.record(&[("kind", js.string("stop"))]),
            _ => Ok(provider),
        }
    }

    async fn finish(&self, scope: &Scope<J>, context: J::Value, stream: J::Value) -> JsResult<J> {
        let js = self.js;
        let assembler = js.get(&stream, "assembler")?;
        let assembly = self.classify_assembly(&context, &assembler)?;
        let invalid = self.invalid_round_call(&context, &assembly)?;
        let blocks = self.retained_content(assembly.classified, &invalid)?;
        let finish = self.resolve(assembly.provider, invalid, js.boolean(assembly.stripped))?;
        let message = self.assistant(&context, [&assembler, &blocks], assembly.retained)?;
        let calls = self.call_requests(&message)?;
        let after_calls = js.get(&context, "afterToolCallIds")?;
        let has_calls = self.has_items(&calls)?;
        let timing = self.hook(
            "contentTiming",
            &[js.boolean(has_calls), js.boolean(self.has_items(&after_calls)?)],
        )?;
        self.emit_text_ends(scope, &context, [&assembly.text, &blocks, &finish])
            .await?;
        self.emit_round_end(scope, &context, [&assembler, &message, &calls, &finish])
            .await?;
        if !has_calls || js.truthy(&js.get(&context, "finalOutput")?) {
            self.emit_step_end(scope, &context).await?;
        }
        self.result(
            &context,
            &stream,
            [assembler, message, finish, calls, after_calls, timing, assembly.dropped],
        )
    }

    fn assistant(&self, context: &J::Value, [assembler, blocks]: [&J::Value; 2], retained: bool) -> JsResult<J> {
        let js = self.js;
        if !self.has_items(blocks)? {
            return Ok(js.undefined());
        }
        let replay = if retained {
            js.undefined()
        } else {
            js.get(assembler, "replayState")?
        };
        self.hook(
            "createAssistant",
            &[js.get(context, "options")?, blocks.clone(), replay],
        )
    }

    fn result(
        &self,
        context: &J::Value,
        stream: &J::Value,
        [assembler, message, finish, calls, after_calls, timing, dropped]: [J::Value; 7],
    ) -> JsResult<J> {
        let js = self.js;
        let result = js.record(&[("trace", js.get(context, "trace")?)])?;
        self.optional(&result, "message", message)?;
        js.define(&result, "finish", &finish)?;
        self.optional(&result, "usage", js.get(&assembler, "usage")?)?;
        self.optional(&result, "report", js.get(stream, "modelCallReport")?)?;
        for key in ["usageRequired", "usageUnavailable"] {
            if js.truthy(&js.get(stream, key)?) {
                js.define(&result, key, &js.boolean(true))?;
            }
        }
        js.define(&result, "calls", &calls)?;
        js.define(&result, "afterToolCallIds", &after_calls)?;
        js.define(&result, "timing", &timing)?;
        if self.has_items(&dropped)? {
            js.define(&result, "droppedDuplicateCalls", &dropped)?;
        }
        Ok(result)
    }
}
