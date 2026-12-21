use super::{Js, JsResult, RoundResult, assembly::Assembly, overlay};

impl<J: Js> RoundResult<J> {
    pub(super) fn invalid_round_call(&self, context: &J::Value, assembly: &Assembly<J>) -> JsResult<J> {
        let js = self.js;
        let options = js.get(context, "options")?;
        let final_output = js.truthy(&js.get(context, "finalOutput")?);
        let structured = self.structured_failure(&options, assembly, final_output)?;
        if final_output && self.has_any(&assembly.classified, "tool-call")? {
            return self.failure(
                js.string("INVALID_TOOL_CALL"),
                js.string("model emitted a host tool call during the final output phase"),
            );
        }
        if !js.is_undefined(&structured) {
            return Ok(structured);
        }
        self.hook(
            "invalidHostToolCall",
            &[assembly.classified.clone(), js.get(&options, "history")?],
        )
    }

    fn structured_failure(&self, options: &J::Value, assembly: &Assembly<J>, final_output: bool) -> JsResult<J> {
        let js = self.js;
        if !final_output
            || !js.equal(
                &js.opt_get(&js.get(options, "outputFormat")?, "type")?,
                &js.string("json_schema"),
            )
            || (!assembly.stripped && self.tag(&assembly.provider, "kind")? != "stop")
        {
            return Ok(js.undefined());
        }
        let text = self.hook("textOf", std::slice::from_ref(&assembly.classified))?;
        if self.valid_json(text, js.get(options, "validateOutput")?)? {
            return Ok(js.undefined());
        }
        self.failure(
            js.string("MALFORMED_RESPONSE"),
            js.string("model returned invalid JSON or failed the structured output validator"),
        )
    }

    fn valid_json(&self, text: J::Value, validator: J::Value) -> JsResult<J, bool> {
        let js = self.js;
        let validate = || {
            let value = js.parse(text)?;
            if !js.nullish(&validator) {
                js.invoke(&validator, &js.undefined(), &[value])?;
            }
            Ok(())
        };
        match validate() {
            Ok(()) => Ok(true),
            Err(error) => {
                js.caught(error)?;
                Ok(false)
            }
        }
    }

    pub(super) fn retained_content(&self, classified: J::Value, invalid: &J::Value) -> JsResult<J> {
        let js = self.js;
        let blocks = if js.is_undefined(invalid) {
            classified
        } else {
            self.without_calls(&classified)?
        };
        if !self.has_any(&blocks, "tool-call")? {
            return Ok(blocks);
        }
        let marker = js.get(&self.hooks, "unchangedMarker")?;
        let strip = js.function(move |[block, _, _]| {
            if !js.equal(&js.get(&block, "type")?, &js.string("text")) {
                return Ok(block);
            }
            let text = js.get(&block, "text")?;
            let text = js.call(&text, "replaceAll", &[marker.clone(), js.string("")])?;
            overlay(js, block, &[("text", text)])
        })?;
        js.call(&blocks, "map", &[strip])
    }

    fn without_calls(&self, blocks: &J::Value) -> JsResult<J> {
        let js = self.js;
        let captured = js.array(&[])?;
        let items = captured.clone();
        let collect = js.function(move |[block, _, _]| {
            let tag = js.get(&block, "type")?;
            js.call(&items, "push", &[block])?;
            Ok(tag)
        })?;
        let plan = self.hook(
            "planBlockProjection",
            &[blocks.clone(), collect, js.get(&self.hooks, "truncated")?],
        )?;
        if js.is_undefined(&plan) {
            let retain = js.function(move |[block, _, _]| {
                Ok(js.boolean(!js.equal(&js.get(&block, "type")?, &js.string("tool-call"))))
            })?;
            return js.call(blocks, "filter", &[retain]);
        }
        let retain = js.function(move |[_, index, _]| {
            let index = js.numeric(&index).unwrap_or_default().to_string();
            Ok(js.boolean(js.equal(&js.get(&plan, &index)?, &js.number(1.0))))
        })?;
        js.call(&captured, "filter", &[retain])
    }

    pub(super) fn call_requests(&self, message: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.nullish(message) {
            return js.array(&[]);
        }
        let blocks = js.get(message, "content")?;
        let is_call = js.function(move |[block, _, _]| {
            Ok(js.boolean(js.equal(&js.get(&block, "type")?, &js.string("tool-call"))))
        })?;
        let calls = js.call(&blocks, "filter", &[is_call])?;
        let request = js.function(move |[block, _, _]| {
            js.record(&[
                ("callId", js.get(&block, "id")?),
                ("toolName", js.get(&block, "name")?),
                ("rawArguments", js.get(&block, "arguments")?),
            ])
        })?;
        js.call(&calls, "map", &[request])
    }
}
