use super::{Js, JsResult, RoundResult, Scope};

impl<J: Js> RoundResult<J> {
    async fn emit(&self, scope: &Scope<J>, context: &J::Value, event: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let emit = js.get(context, "emit")?;
        scope.wait_result(js.invoke(&emit, &js.undefined(), &[event])).await?;
        Ok(())
    }

    pub(super) async fn emit_step_end(&self, scope: &Scope<J>, context: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let event = js.record(&[
            ("type", js.string("step-end")),
            ("turn", js.get(context, "turn")?),
            ("step", js.get(context, "step")?),
            ("trace", js.get(context, "trace")?),
        ])?;
        self.emit(scope, context, event).await
    }

    pub(super) async fn emit_text_ends(
        &self,
        scope: &Scope<J>,
        context: &J::Value,
        [text, blocks, finish]: [&J::Value; 3],
    ) -> JsResult<J, ()> {
        let js = self.js;
        if !self.has_any(blocks, "text")? {
            return Ok(());
        }
        let get_index = js.function(move |[item, _, _]| js.get(&item, "index"))?;
        let indexes = js.call(text, "map", &[get_index])?;
        let incomplete = matches!(self.tag(finish, "kind")?.as_str(), "error" | "aborted" | "max-tokens");
        let trace = js.get(context, "trace")?;
        let iterator = js.call(blocks, "values", &[])?;
        let mut position = 0_u32;
        while let Some(block) = self.next_block(&iterator)? {
            if !self.is(&block, "text")? {
                continue;
            }
            let index = js.get(&indexes, &position.to_string())?;
            position = position.saturating_add(1);
            if !js.is_undefined(&index) {
                let event = self.text_end(&block, [index, trace.clone()], incomplete)?;
                self.emit(scope, context, event).await?;
            }
        }
        Ok(())
    }

    fn next_block(&self, iterator: &J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let item = js.call(iterator, "next", &[])?;
        if js.truthy(&js.get(&item, "done")?) {
            return Ok(None);
        }
        Ok(Some(js.get(&item, "value")?))
    }

    fn text_end(&self, block: &J::Value, [index, trace]: [J::Value; 2], incomplete: bool) -> JsResult<J> {
        let js = self.js;
        let text = js.get(block, "text")?;
        let phase = js.get(block, "phase")?;
        let phase = if js.nullish(&phase) {
            js.string("final-answer")
        } else {
            phase
        };
        let event = js.record(&[
            ("type", js.string("text-end")),
            ("index", index),
            ("text", text),
            ("phase", phase),
            ("trace", trace),
        ])?;
        if incomplete {
            js.define(&event, "incomplete", &js.boolean(true))?;
        }
        Ok(event)
    }

    pub(super) async fn emit_round_end(
        &self,
        scope: &Scope<J>,
        context: &J::Value,
        [assembler, message, calls, finish]: [&J::Value; 4],
    ) -> JsResult<J, ()> {
        let js = self.js;
        let at = self.hook("now", &[])?;
        let kind = self.tag(finish, "kind")?;
        let output = self.span_output(message, calls)?;
        let status = match kind.as_str() {
            "error" => "error",
            "aborted" => "aborted",
            _ => "success",
        };
        let event = js.record(&[
            ("type", js.string("span-end")),
            ("trace", js.get(context, "trace")?),
            ("at", at),
            ("status", js.string(status)),
            ("output", output),
        ])?;
        self.optional(&event, "usage", js.get(assembler, "usage")?)?;
        if matches!(kind.as_str(), "error" | "aborted") {
            let failure = js.get(finish, "failure")?;
            let error = js.record(&[
                ("type", js.string("ModelError")),
                ("message", js.get(&failure, "message")?),
                ("code", js.get(&failure, "code")?),
            ])?;
            js.define(&event, "error", &error)?;
        }
        self.emit(scope, context, event).await
    }

    fn span_output(&self, message: &J::Value, calls: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.is_undefined(message) {
            return Ok(js.undefined());
        }
        let blocks = js.get(message, "content")?;
        let text = self.hook("textOf", std::slice::from_ref(&blocks))?;
        let commentary = self.span_text(&blocks, "text", true)?;
        let reasoning = self.span_text(&blocks, "reasoning", false)?;
        js.record(&[
            ("text", text),
            ("commentary", commentary),
            ("reasoning", reasoning),
            ("toolCalls", js.get(calls, "length")?),
        ])
    }

    fn span_text(&self, blocks: &J::Value, kind: &str, require_commentary: bool) -> JsResult<J> {
        let js = self.js;
        let kind = js.string(kind);
        let extract = js.function(move |[block, _, _]| {
            let keep = js.equal(&js.get(&block, "type")?, &kind)
                && (!require_commentary || js.equal(&js.get(&block, "phase")?, &js.string("commentary")));
            if keep {
                js.array(&[js.get(&block, "text")?])
            } else {
                js.array(&[])
            }
        })?;
        js.call(blocks, "flatMap", &[extract])
    }
}
