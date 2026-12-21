mod effects;
mod projection;
mod summary;

use super::{Js, JsResult, overlay};
use crate::js_glue::promise::{Scope, promise};

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let method = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let first = js.get(&args, "1")?;
    let second = js.get(&args, "2")?;
    let third = js.get(&args, "3")?;
    let round = Round { js, hooks };
    match method.as_str() {
        "context" => round.context(first),
        "summary" => round.summary(first, second),
        "project" => round.project_decision(first, second),
        "effects" => round.effects(first, second),
        "emit" => promise(js, move |scope| async move {
            round.emit_start(&scope, [first, second, third]).await
        }),
        _ => Err(js.error("TypeError", "Unknown model round request command")),
    }
}

struct Round<J: Js> {
    js: J,
    hooks: J::Value,
}

impl<J: Js> Round<J> {
    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.hooks, key, args)
    }

    fn tagged(&self, value: &J::Value, key: &str, tag: &str) -> JsResult<J, bool> {
        Ok(self.js.equal(&self.js.opt_get(value, key)?, &self.js.string(tag)))
    }

    fn if_present(&self, target: &J::Value, key: &str, value: J::Value) -> JsResult<J, ()> {
        if !self.js.is_undefined(&value) {
            self.js.set(target, key, &value)?;
        }
        Ok(())
    }

    fn context(&self, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let options = js.get(&input, "options")?;
        let root = js.get(&input, "root")?;
        let step = js.get(&input, "step")?;
        let phase = js.get(&input, "phase")?;
        let forced = js.equal(&phase, &js.string("forced-final"));
        let final_output = forced || js.equal(&phase, &js.string("final"));
        let context = overlay(js, input.clone(), &[])?;
        let position = js.get(&input, "position")?;
        let position = if js.nullish(&position) {
            js.record(&[("workStep", step), ("finalizing", js.boolean(false))])?
        } else {
            position
        };
        js.set(&context, "position", &position)?;
        js.set(&context, "forcedFinal", &js.boolean(forced))?;
        js.set(&context, "finalOutput", &js.boolean(final_output))?;
        let trace = js.record(&[
            ("traceId", js.get(&root, "traceId")?),
            ("spanId", self.hook("createSpanId", &[])?),
            ("parentSpanId", js.get(&root, "spanId")?),
        ])?;
        js.set(&context, "trace", &self.hook("detachedFrozen", &[trace])?)?;
        let history = js.get(&options, "history")?;
        let messages = self.hook("normalizeToolPairing", &[js.call(&history, "messages", &[])?])?;
        js.set(&context, "initialMessages", &messages)?;
        js.set(
            &context,
            "afterToolCallIds",
            &self.hook("recentToolResultIds", std::slice::from_ref(&history))?,
        )?;
        js.set(&context, "generation", &js.call(&history, "generation", &[])?)?;
        js.set(
            &context,
            "entries",
            &js.get(&js.call(&history, "entries", &[])?, "length")?,
        )?;
        Ok(context)
    }

    fn history(&self, context: &J::Value) -> JsResult<J> {
        self.js.get(&self.js.get(context, "options")?, "history")
    }

    fn at(&self, array: &J::Value, index: J::Value) -> JsResult<J> {
        let index = self.js.numeric(&index).unwrap_or_default().to_string();
        self.js.get(array, &index)
    }

    fn map_key(&self, array: &J::Value, key: &'static str) -> JsResult<J> {
        let js = self.js;
        let callback = js.function(move |[value, _, _]| js.get(&value, key))?;
        js.call(array, "map", &[callback])
    }

    fn aborted(&self, signal: &J::Value) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.js.get(signal, "aborted")?))
    }

    fn boundary(&self, context: &J::Value, active: bool) -> JsResult<J> {
        self.hook(
            "observeModelRequestBoundary",
            &[self.history(context)?, self.js.boolean(active)],
        )
    }
}
