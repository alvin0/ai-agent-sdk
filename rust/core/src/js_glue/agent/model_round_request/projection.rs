use super::{Js, JsResult, Round};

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
        let fact = js.bind_private(&fact, &[js.undefined(), proposed.clone()])?;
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
        let map = js.bind_private(&map, &[js.undefined(), proposed, messages])?;
        self.hook("normalizeToolPairing", &[js.call(&plan, "map", &[map])?])
    }

    fn concat_arrays(&self, left: J::Value, right: J::Value) -> JsResult<J> {
        let js = self.js;
        let array = js.global_value("Array")?;
        let left = js.call(&array, "from", &[left])?;
        let right = js.call(&array, "from", &[right])?;
        js.call(&left, "concat", &[right])
    }
}
