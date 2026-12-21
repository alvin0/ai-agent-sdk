use super::{Effects, Js, JsResult, Round, Scope, promise};

impl<J: Js> Effects<J> {
    pub(super) fn project(self) -> JsResult<J> {
        let js = self.round.js;
        promise(js, |scope| async move {
            let context = self.context()?;
            let options = js.get(&context, "options")?;
            let lifecycle = js.get(&options, "lifecycleScope")?;
            let has_pending = if js.nullish(&lifecycle) {
                false
            } else {
                let registry = js.get(&lifecycle, "registry")?;
                let registered = js.call(&registry, "registrations", &[js.string("UserPromptSubmit")])?;
                js.truthy(&js.get(&registered, "length")?) && self.round.pending(&context)?
            };
            let projection = if has_pending {
                self.inspect_and_project(&scope, &context, [lifecycle, options]).await?
            } else {
                self.round.project_request(context, js.get(&self.state, "decision")?)?
            };
            js.set(&self.state, "projection", &projection)?;
            Ok(js.undefined())
        })
    }

    async fn inspect_and_project(
        &self,
        scope: &Scope<J>,
        context: &J::Value,
        [lifecycle, options]: [J::Value; 2],
    ) -> JsResult<J> {
        let js = self.round.js;
        self.round.boundary(context, true)?;
        let incoming = (|| {
            let decide = self.inspect_callback(context, lifecycle)?;
            self.run_optional(decide, [js.get(context, "signal")?, options], "UserPromptSubmit")
        })();
        let result = scope.wait_result(incoming).await;
        if result.is_err() {
            self.round.boundary(context, false)?;
        }
        result
    }

    fn inspect_callback(&self, context: &J::Value, lifecycle: J::Value) -> JsResult<J> {
        let js = self.round.js;
        let hooks = self.round.hooks.clone();
        let callback = js.function5(move |[context, lifecycle, state, args, _]| {
            let round = Round {
                js,
                hooks: hooks.clone(),
            };
            promise(js, |scope| async move {
                let signal = js.get(&args, "signal")?;
                round.inspect_prompts(&scope, &context, [lifecycle, signal]).await?;
                round.project_request(context, js.get(&state, "decision")?)
            })
        })?;
        js.call(
            &callback,
            "bind",
            &[js.undefined(), context.clone(), lifecycle, self.state.clone()],
        )
    }
}

impl<J: Js> Round<J> {
    fn pending(&self, context: &J::Value) -> JsResult<J, bool> {
        Ok(self
            .js
            .truthy(&self.hook("hasPendingPrompts", &[self.history(context)?])?))
    }

    async fn inspect_prompts(
        &self,
        scope: &Scope<J>,
        context: &J::Value,
        [lifecycle, signal]: [J::Value; 2],
    ) -> JsResult<J, ()> {
        let js = self.js;
        let history = self.history(context)?;
        loop {
            scope
                .wait_result(self.hook(
                    "inspectPendingPrompts",
                    &[lifecycle.clone(), history.clone(), signal.clone()],
                ))
                .await?;
            let messages = scope.wait_result(js.call(&lifecycle, "flush", &[])).await?;
            for message in js.elements(&messages)? {
                let entry = js.record(&[("kind", js.string("user")), ("message", message)])?;
                js.call(&history, "append", &[entry])?;
            }
            js.call(&signal, "throwIfAborted", &[])?;
            if !self.pending(context)? {
                return Ok(());
            }
        }
    }
}
