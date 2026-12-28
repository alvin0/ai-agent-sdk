use super::{Js, JsResult, Round};

impl<J: Js> Round<J> {
    pub(super) fn summary(&self, request: J::Value, retention: J::Value) -> JsResult<J> {
        let js = self.js;
        let messages = js.get(&request, "messages")?;
        let messages = if js.nullish(&messages) {
            js.array(&[])?
        } else {
            messages
        };
        let length = js.get(&messages, "length")?;
        let callback = self.summary_facts(&request, messages)?;
        let summary = self.hook("agentPolicy", &[js.string("turnRequestSummary"), length, callback])?;
        let preview = js.get(&summary, "messages")?;
        let omitted = js.get(&summary, "earlierMessagesOmitted")?;
        let result = js.object()?;
        js.copy_except(&result, &summary, &["messages", "earlierMessagesOmitted"])?;
        self.if_present(&result, "toolChoice", js.get(&request, "toolChoice")?)?;
        self.if_present(&result, "imageRetention", retention)?;
        self.if_present(&result, "earlierMessagesOmitted", omitted)?;
        js.set(&result, "messages", &preview)?;
        Ok(result)
    }

    fn summary_facts(&self, request: &J::Value, messages: J::Value) -> JsResult<J> {
        let js = self.js;
        let hooks = self.hooks.clone();
        let callback = js.function5(move |[request, messages, kind, index, _]| {
            let round = Self {
                js,
                hooks: hooks.clone(),
            };
            match js.text(&kind).as_deref() {
                Some("last") => js.opt_get(&js.call(&messages, "at", &[js.number(-1.0)])?, "id"),
                Some("system") => js.get(&request, "system"),
                Some("tools") => round.summary_tools(&request),
                _ => round.preview(round.at(&messages, index)?),
            }
        })?;
        js.bind_private(&callback, &[js.undefined(), request.clone(), messages])
    }

    fn summary_tools(&self, request: &J::Value) -> JsResult<J> {
        let js = self.js;
        let tools = js.get(request, "tools")?;
        if js.truthy(&js.opt_get(&tools, "length")?) {
            self.map_key(&js.get(request, "tools")?, "name")
        } else {
            Ok(js.undefined())
        }
    }

    fn preview(&self, message: J::Value) -> JsResult<J> {
        let js = self.js;
        let hooks = self.hooks.clone();
        let block_preview = js.function(move |[block, _, _]| {
            Self {
                js,
                hooks: hooks.clone(),
            }
            .block_preview(block)
        })?;
        let blocks = js.call(&js.get(&message, "content")?, "map", &[block_preview])?;
        js.record(&[
            ("role", js.get(&message, "role")?),
            ("producer", js.get(&js.get(&message, "source")?, "kind")?),
            ("blocks", blocks),
        ])
    }

    fn block_preview(&self, block: J::Value) -> JsResult<J> {
        let js = self.js;
        let kind = js.get(&block, "type")?;
        let preview = js.record(&[("type", kind.clone())])?;
        match js.text(&kind).as_deref() {
            Some("text" | "reasoning") => js.define(&preview, "text", &js.get(&block, "text")?)?,
            Some("tool-call") => {
                js.define(&preview, "name", &js.get(&block, "name")?)?;
                js.define(&preview, "arguments", &js.get(&block, "arguments")?)?;
            }
            Some("tool-result") => {
                js.define(&preview, "text", &self.hook("textOf", &[js.get(&block, "content")?])?)?;
            }
            _ => {}
        }
        Ok(preview)
    }
}
