use super::{Js, JsResult, RoundResult, overlay};
use std::cell::Cell;

pub(super) struct Assembly<J: Js> {
    pub provider: J::Value,
    pub retained: bool,
    pub text: J::Value,
    pub classified: J::Value,
    pub stripped: bool,
    pub dropped: J::Value,
}

impl<J: Js> RoundResult<J> {
    pub(super) fn classify_assembly(&self, context: &J::Value, assembler: &J::Value) -> JsResult<J, Assembly<J>> {
        let js = self.js;
        let (provider, retained, blocks) = self.read_assembly(assembler)?;
        let canonical = self.canonical_text(assembler, retained)?;
        let hinted = self.hint_text(blocks, &canonical)?;
        let forced = js.truthy(&js.get(context, "forcedFinal")?);
        let last_call = js.call(&hinted, "findLastIndex", &[self.is_call()?])?;
        let stripped = self.strip_calls(&hinted, &provider, (forced, last_call))?;
        let had_answer = self.has_answer(&stripped)?;
        let classified = if had_answer {
            stripped
        } else {
            self.hook(
                "classifyTextPhases",
                &[
                    hinted,
                    js.boolean(self.tag(context, "phase")? == "process"),
                    js.get(assembler, "hasToolCalls")?,
                ],
            )?
        };
        let history = js.get(&js.get(context, "options")?, "history")?;
        let deduped = self.hook("dropDuplicateToolCalls", &[classified, history])?;
        Ok(Assembly {
            provider,
            retained,
            text: canonical,
            stripped: had_answer,
            classified: js.get(&deduped, "blocks")?,
            dropped: js.get(&deduped, "dropped")?,
        })
    }

    fn read_assembly(&self, assembler: &J::Value) -> JsResult<J, (J::Value, bool, J::Value)> {
        let js = self.js;
        let provider = js.get(assembler, "finish")?;
        let interrupted = self.tag(&provider, "kind")? == "aborted";
        let method = if interrupted { "interruptedBlocks" } else { "blocks" };
        match js.call(assembler, method, &[]) {
            Ok(blocks) => Ok((provider, interrupted, blocks)),
            Err(error) => {
                let message = self.hook("messageOf", &[js.caught(error)?])?;
                let prefix = js.get(&js.global_value("String")?, "prototype")?;
                let message = js.invoke(
                    &js.get(&prefix, "concat")?,
                    &js.string("model adapter emitted an invalid block sequence: "),
                    &[message],
                )?;
                let failure = self.failure(js.string("INVALID_MODEL_STREAM"), message)?;
                let finish = js.record(&[("kind", js.string("error")), ("failure", failure)])?;
                Ok((finish, true, js.call(assembler, "interruptedBlocks", &[])?))
            }
        }
    }

    fn canonical_text(&self, assembler: &J::Value, retained: bool) -> JsResult<J> {
        let js = self.js;
        let texts = js.call(assembler, "textBlocks", &[])?;
        if !retained {
            return Ok(texts);
        }
        let keep = js.function(move |[item, _, _]| {
            let text = js.get(&js.get(&item, "block")?, "text")?;
            Ok(js.boolean(nonempty(js, &text)?))
        })?;
        js.call(&texts, "filter", &[keep])
    }

    fn hint_text(&self, blocks: J::Value, canonical: &J::Value) -> JsResult<J> {
        let js = self.js;
        let position = Cell::new(0_u32);
        let canonical = canonical.clone();
        let apply = js.function(move |[block, _, _]| {
            if !js.equal(&js.get(&block, "type")?, &js.string("text")) {
                return Ok(block);
            }
            let index = position.get();
            position.set(index.saturating_add(1));
            let info = js.get(&canonical, &index.to_string())?;
            if js.is_undefined(&js.get(&block, "phase")?) && js.truthy(&js.opt_get(&info, "beforeNativeCall")?) {
                return overlay(js, block, &[("phase", js.string("commentary"))]);
            }
            Ok(block)
        })?;
        js.call(&blocks, "map", &[apply])
    }

    fn is_call(&self) -> JsResult<J> {
        let js = self.js;
        js.function(move |[block, _, _]| Ok(js.boolean(js.equal(&js.get(&block, "type")?, &js.string("tool-call")))))
    }

    fn strip_calls(
        &self,
        blocks: &J::Value,
        provider: &J::Value,
        (forced, last_call): (bool, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        if !forced
            || !matches!(self.tag(provider, "kind")?.as_str(), "tool-calls" | "stop")
            || js.numeric(&last_call).is_none_or(|value| value < 0.0)
        {
            return Ok(js.undefined());
        }
        let end = self.hook(
            "roundCommentaryEnd",
            &[
                js.get(blocks, "length")?,
                last_call,
                js.get(&self.hooks, "includeBoundary")?,
            ],
        )?;
        let end = js.numeric(&end).unwrap_or_default();
        let project = js.function(move |[block, index, _]| strip_block(js, block, index, end))?;
        js.call(blocks, "flatMap", &[project])
    }

    fn has_answer(&self, stripped: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        if js.is_undefined(stripped) {
            return Ok(false);
        }
        let answer = js.function(move |[block, _, _]| {
            let valid = js.equal(&js.get(&block, "type")?, &js.string("text"))
                && !js.equal(&js.get(&block, "phase")?, &js.string("commentary"))
                && nonempty(js, &js.get(&block, "text")?)?;
            Ok(js.boolean(valid))
        })?;
        Ok(js.truthy(&js.call(stripped, "some", &[answer])?))
    }
}

fn strip_block<J: Js>(js: J, block: J::Value, index: J::Value, end: f64) -> JsResult<J> {
    if js.equal(&js.get(&block, "type")?, &js.string("tool-call")) {
        return js.array(&[]);
    }
    if js.equal(&js.get(&block, "type")?, &js.string("text")) && js.is_undefined(&js.get(&block, "phase")?) {
        let phase = if js.numeric(&index).unwrap_or_default() < end {
            "commentary"
        } else {
            "final-answer"
        };
        return js.array(&[overlay(js, block, &[("phase", js.string(phase))])?]);
    }
    js.array(&[block])
}

fn nonempty<J: Js>(js: J, text: &J::Value) -> JsResult<J, bool> {
    let trimmed = js.call(text, "trim", &[])?;
    Ok(!js.equal(&trimmed, &js.string("")))
}
