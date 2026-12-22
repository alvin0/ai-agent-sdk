use super::{Deferred, Js, JsResult, Scope, Tools, as_text, promise};

impl<J: Js> Tools<J> {
    pub(super) async fn request_child(
        &self,
        scope: &Scope<J>,
        input: (J::Value, J::Value),
        retain: bool,
    ) -> JsResult<J> {
        let js = self.js;
        let refused = self.transition("request", js.null())?;
        if !js.nullish(&refused) {
            return self.freeze(refused);
        }
        let admission = js.get(&self.get("step")?, "admission")?;
        let release = js.call(&admission, "retain", &[])?;
        let deferred = Deferred::new(js)?;
        self.set("inFlight", &deferred.promise)?;
        let run = self.clone();
        let body = promise(
            js,
            move |scope| async move { run.run_child(&scope, input, retain).await },
        )?;
        let reject = deferred.reject.clone();
        let run = self.clone();
        let failure = js.function(move |[error, _, _]| {
            run.fatal_error(error.clone(), "fatal")?;
            run.resolve(&reject, error)
        })?;
        js.call(&body, "then", &[deferred.resolve, failure])?;
        let result = scope.wait_result(Ok(deferred.promise)).await;
        self.set("inFlight", &js.undefined())?;
        self.transition("settled", js.null())?;
        js.invoke(&release, &js.undefined(), &[])?;
        result
    }

    fn definition(&self, name: &J::Value) -> JsResult<J> {
        let js = self.js;
        js.call(
            &js.get(&self.get("grant")?, "tools")?,
            "get",
            std::slice::from_ref(name),
        )
    }

    pub(super) fn current(&self, name: &J::Value) -> JsResult<J> {
        let js = self.js;
        let current = js.call(
            &js.get(&self.get("step")?, "programCatalog")?,
            "get",
            std::slice::from_ref(name),
        )?;
        Ok(js.boolean(js.equal(&current, &self.definition(name)?)))
    }

    fn capture(&self, name: &J::Value, args: J::Value) -> JsResult<J> {
        let js = self.js;
        let data = js.array(&[self.state.clone(), name.clone(), args])?;
        let hooks = self.hooks.clone();
        let callback = js.function(move |[data, kind, _]| {
            let run = Self {
                js,
                state: js.get(&data, "0")?,
                hooks: hooks.clone(),
            };
            let name = js.get(&data, "1")?;
            match as_text(js, &kind)?.as_str() {
                "granted" => js.call(&js.get(&run.get("grant")?, "tools")?, "has", &[name]),
                "current" => run.current(&name),
                "defined" => Ok(js.boolean(!js.is_undefined(&run.definition(&name)?))),
                "arguments" => run.serialize_arguments(js.get(&data, "2")?),
                _ => Err(js.error("TypeError", "Unknown program capture effect")),
            }
        })?;
        let callback = js.bind_private(&callback, &[js.undefined(), data])?;
        self.hook(
            "agentPolicy",
            &[js.string("loopProgramCapture"), name.clone(), callback],
        )
    }

    fn serialize_arguments(&self, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let limits = js.record(&[
            ("maxBytes", js.number(65_536.0)),
            ("maxDepth", js.number(64.0)),
            ("maxNodes", js.number(32_768.0)),
            ("maxArrayItems", js.number(16_384.0)),
            ("maxObjectFields", js.number(16_384.0)),
            ("maxKeyBytes", js.number(65_536.0)),
        ])?;
        match self
            .hook("snapshotJsonValue", &[input, limits])
            .and_then(|value| js.call(&js.global_value("JSON")?, "stringify", &[value]))
        {
            Ok(value) => Ok(value),
            Err(error) => {
                js.caught(error)?;
                Ok(js.undefined())
            }
        }
    }

    async fn run_child(&self, scope: &Scope<J>, (name, args): (J::Value, J::Value), retain: bool) -> JsResult<J> {
        let js = self.js;
        let captured = self.capture(&name, args)?;
        if js.has(&captured, "stale")? {
            return self.freeze(self.transition("stale", name)?);
        }
        if js.has(&captured, "ok")? {
            return self.freeze(captured);
        }
        let child = self.child_state(&name, &captured)?;
        child.drive_child(scope, retain).await
    }

    fn child_state(&self, name: &J::Value, captured: &J::Value) -> JsResult<J, Self> {
        let js = self.js;
        let step = self.get("step")?;
        let options = self.get("options")?;
        let outer = self.get("outer")?;
        let outer_id = js.get(&js.get(&outer, "call")?, "callId")?;
        let sequence = self.transition("sequence", js.null())?;
        let id = js.call(&js.string(""), "concat", &[outer_id, js.string(":"), sequence])?;
        let call = self.freeze(js.record(&[
            ("callId", self.hook("ToolCallId", &[id])?),
            ("toolName", name.clone()),
            ("rawArguments", js.get(captured, "arguments")?),
        ])?)?;
        let trace = self.child_trace(&js.get(&outer, "trace")?)?;
        let signal =
            js.combine_abort_signals(&[js.get(&outer, "signal")?, js.get(&self.get("shutdown")?, "signal")?])?;
        let definition = self.definition(name)?;
        let stages = self.construct(
            "ToolStages",
            &[
                options.clone(),
                call.clone(),
                trace,
                signal.clone(),
                js.get(&step, "teardownTimeoutMs")?,
            ],
        )?;
        let state = js.record(&[
            ("program", self.state.clone()),
            ("step", step),
            ("options", options),
            ("outer", outer),
            ("definition", definition),
            ("call", call),
            ("signal", signal),
            ("waits", self.get("waits")?),
            ("stages", stages),
        ])?;
        Ok(Self {
            js,
            state,
            hooks: self.hooks.clone(),
        })
    }
}
