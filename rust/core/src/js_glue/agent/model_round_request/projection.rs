use super::{Js, JsResult, Round, overlay};

impl<J: Js> Round<J> {
    pub(super) fn live_messages(&self, context: &J::Value) -> JsResult<J> {
        let js = self.js;
        let history = self.history(context)?;
        let changed = !js.equal(&js.call(&history, "generation", &[])?, &js.get(context, "generation")?)
            || !js.equal(
                &js.get(&js.call(&history, "entries", &[])?, "length")?,
                &js.get(context, "entries")?,
            );
        if changed {
            return self.hook("normalizeToolPairing", &[js.call(&history, "messages", &[])?]);
        }
        js.get(context, "initialMessages")
    }

    pub(super) fn project_decision(&self, context: J::Value, decision: J::Value) -> JsResult<J> {
        let js = self.js;
        let mut messages = self.live_messages(&context)?;
        if !js.is_undefined(&js.opt_get(&decision, "messages")?) {
            let proposed = js.get(&decision, "messages")?;
            messages = self.project_messages(&context, &decision, [messages, proposed])?;
        }
        let prepend = js.opt_get(&decision, "prepend")?;
        if !js.is_undefined(&prepend) {
            let list = self.concat_arrays(prepend, messages)?;
            messages = js.call(&js.global_value("Object")?, "freeze", &[list])?;
        }
        Ok(messages)
    }

    fn project_messages(
        &self,
        context: &J::Value,
        decision: &J::Value,
        [messages, proposed]: [J::Value; 2],
    ) -> JsResult<J> {
        let js = self.js;
        let original = self.hook("stepProjectionSources", std::slice::from_ref(decision))?;
        let original = if js.nullish(&original) {
            let ids = self.map_key(&js.get(context, "initialMessages")?, "id")?;
            js.new_instance("Set", &[ids])?
        } else {
            original
        };
        let input = js.record(&[
            ("original", js.call(&js.global_value("Array")?, "from", &[original])?),
            ("current", self.map_key(&messages, "id")?),
            ("proposed", self.map_key(&proposed, "id")?),
        ])?;
        let fact = js.function5(move |[proposed, _, index, _, _]| {
            let index = js.numeric(&index).unwrap_or_default().to_string();
            let message = js.get(&proposed, &index)?;
            Ok(js.boolean(js.equal(&js.get(&js.get(&message, "source")?, "kind")?, &js.string("app"))))
        })?;
        let fact = js.call(&fact, "bind", &[js.undefined(), proposed.clone()])?;
        let plan = self.hook("agentPolicy", &[js.string("turnRoundProjection"), input, fact])?;
        let map = js.function5(move |[proposed, messages, entry, _, _]| {
            let source = if js.equal(&js.get(&entry, "0")?, &js.string("proposed")) {
                proposed
            } else {
                messages
            };
            let index = js.numeric(&js.get(&entry, "1")?).unwrap_or_default().to_string();
            js.get(&source, &index)
        })?;
        let map = js.call(&map, "bind", &[js.undefined(), proposed, messages])?;
        self.hook("normalizeToolPairing", &[js.call(&plan, "map", &[map])?])
    }

    pub(super) fn project_request(&self, context: J::Value, decision: J::Value) -> JsResult<J> {
        let js = self.js;
        let messages = self.project_decision(context.clone(), decision)?;
        let options = js.get(&context, "options")?;
        let retention = self.hook(
            "imageRetentionForRun",
            &[options.clone(), js.get(&options, "imageRetention")?],
        )?;
        let result = js.object()?;
        if js.is_undefined(&retention) {
            js.set(&result, "request", &self.request(&context, messages)?)?;
        } else {
            let projection = self.hook("retainLatestImagesInMessages", &[messages, retention])?;
            js.set(
                &result,
                "request",
                &self.request(&context, js.get(&projection, "messages")?)?,
            )?;
            js.set(&result, "imageRetention", &js.get(&projection, "metrics")?)?;
        }
        Ok(result)
    }

    fn request(&self, context: &J::Value, messages: J::Value) -> JsResult<J> {
        let js = self.js;
        let options = js.get(context, "options")?;
        let forced = js.get(context, "forcedFinal")?;
        let final_output = js.truthy(&js.get(context, "finalOutput")?);
        let system = self.hook("systemText", &[options.clone(), forced])?;
        let format = self.output_format(&options, final_output)?;
        let request = overlay(js, js.get(&options, "config")?, &[("messages", messages)])?;
        if js.truthy(&js.get(&system, "length")?) {
            js.set(&request, "system", &system)?;
        }
        self.with_tools(&options, final_output, &request)?;
        for policy in ["imagePolicy", "documentPolicy"] {
            self.if_present(&request, policy, js.get(&options, policy)?)?;
        }
        self.if_present(&request, "outputFormat", format)?;
        Ok(request)
    }

    fn output_format(&self, options: &J::Value, final_output: bool) -> JsResult<J> {
        let js = self.js;
        if !final_output && self.tagged(&js.get(options, "outputFormat")?, "type", "json_schema")? {
            return js.record(&[("type", js.string("text"))]);
        }
        js.get(options, "outputFormat")
    }

    fn with_tools(&self, options: &J::Value, final_output: bool, request: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let choice = if final_output {
            js.string("none")
        } else {
            js.get(options, "toolChoice")?
        };
        let schemas = self.hook("modelToolSchemas", &[js.get(options, "tools")?, choice.clone()])?;
        let native = js.get(options, "nativeTools")?;
        let native = if js.nullish(&native) { js.array(&[])? } else { native };
        let tools = self.concat_arrays(schemas, native)?;
        if js.truthy(&js.get(&tools, "length")?) {
            js.set(request, "tools", &tools)?;
            self.if_present(request, "toolChoice", choice)?;
        } else if !final_output || !js.truthy(&js.opt_get(&js.get(options, "experimentalPrograms")?, "length")?) {
            self.if_present(request, "toolChoice", js.get(options, "toolChoice")?)?;
        }
        Ok(())
    }

    fn concat_arrays(&self, left: J::Value, right: J::Value) -> JsResult<J> {
        let js = self.js;
        let array = js.global_value("Array")?;
        let left = js.call(&array, "from", &[left])?;
        let right = js.call(&array, "from", &[right])?;
        js.call(&left, "concat", &[right])
    }
}
