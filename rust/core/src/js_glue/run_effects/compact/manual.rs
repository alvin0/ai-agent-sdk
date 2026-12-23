use super::{Host, Js, JsResult, Rc, RefCell, Scope};

struct Manual<J: Js> {
    id: J::Value,
    trace: J::Value,
    started: J::Value,
    observation: J::Value,
    boundary: J::Value,
    signal: J::Value,
    configuration: J::Value,
    correlation: J::Value,
    report: Rc<RefCell<J::Value>>,
}

impl<J: Js> Host<J> {
    fn trace_field(&self, key: &'static str) -> JsResult<J> {
        self.j
            .opt_get_static(&self.j.get_static(&self.options()?, "trace")?, key)
    }
    fn begin(&self, context: &J::Value) -> JsResult<J, Manual<J>> {
        let j = self.j;
        let id = self.call("runTraceId", &[])?;
        let trace = self.trace_field("traceId")?;
        let trace = if j.nullish(&trace) {
            self.call("runTraceId", &[])?
        } else {
            trace
        };
        let started = self.stamp()?;
        let observation = j.get_static(&self.options()?, "observation")?;
        let boundary = if j.is_undefined(&observation) {
            j.undefined()
        } else if j.has(&observation, "requiredBoundary")? {
            j.record_static(&[("requiredBoundary", j.get_static(&observation, "requiredBoundary")?)])?
        } else {
            j.record_static(&[("defaultMode", j.get_static(&observation, "mode")?)])?
        };
        let [signal, configuration] = j.read_slots(context, ["signal", "configuration"])?;
        let span = self.call("runSpanId", &[])?;
        let parent = self.trace_field("parentSpanId")?;
        let correlation = j.record_static(&[
            ("runId", id.clone()),
            ("traceId", trace.clone()),
            ("spanId", span),
            ("parentSpanId", if j.nullish(&parent) { j.null() } else { parent }),
            ("sessionId", j.get_static(&self.owner, "conversationId")?),
            ("conversationId", j.get_static(&self.owner, "conversationId")?),
        ])?;
        Ok(Manual {
            id,
            trace,
            started,
            observation,
            boundary,
            signal,
            configuration,
            correlation,
            report: Rc::new(RefCell::new(j.undefined())),
        })
    }
    fn context_field(&self, k: &'static str) -> JsResult<J> {
        let source = if k == "providerOptions" {
            self.j.get_static(&self.owner, "definition")?
        } else {
            self.options()?
        };
        self.j.get_static(&source, k)
    }
    fn context(&self, m: &Manual<J>, enabled: &J::Value) -> JsResult<J> {
        let j = self.j;
        let config = &m.configuration;
        if j.is_undefined(config) {
            return Ok(j.undefined());
        }
        let definition = || j.get_static(&self.owner, "definition");
        let mut fields = vec![("agentId", j.get_static(&definition()?, "id")?)];
        for (k, name) in [
            ("observation", "observation"),
            ("observationResource", "resource"),
            ("providerOptions", "providerOptions"),
        ] {
            let get = || self.context_field(k);
            if !j.is_undefined(&get()?) {
                fields.push((name, get()?));
            }
        }
        fields.push(("correlation", m.correlation.clone()));
        if !j.is_undefined(&j.get_static(config, "logger")?) {
            let logger = j.call_static(config, "logger", std::slice::from_ref(&m.correlation))?;
            fields.push(("logger", logger));
        }
        fields.push(("terminalCheckpointOwner", j.get_static(enabled, "owner")?));
        j.record_static(&fields)
    }
    async fn invoke_manual(&self, s: &Scope<J>, m: &Manual<J>, [input, tools, ctx]: [J::Value; 3]) -> JsResult<J> {
        let j = self.j;
        j.call_static(&m.signal, "throwIfAborted", &[])?;
        let policy = if j.equal(&input, &j.boolean(false)) {
            input
        } else {
            self.copy(input)?
        };
        let setting = j.record_static(&[
            ("id", m.id.clone()),
            ("stamp", m.started.clone()),
            ("setting", policy.clone()),
        ])?;
        let enabled = j.get_static(&self.send("commitCompaction", j.object()?, setting)?, "value")?;
        if !j.truthy(&enabled) {
            return Ok(j.null());
        }
        let report = m.report.clone();
        let delivery = j.record_static(&[
            ("trigger", j.get_static(&enabled, "trigger")?),
            ("tools", tools),
            ("lifecycle", j.get_static(&ctx, "lifecycle")?),
            (
                "summaryReport",
                j.function(move |[r, _, _]| {
                    report.replace(r);
                    Ok(j.undefined())
                })?,
            ),
            ("context", self.context(m, &enabled)?),
        ])?;
        s.wait_result(self.clone().run(policy, m.signal.clone(), delivery))
            .await
    }
    pub(super) async fn manual(&self, s: &Scope<J>, args: [J::Value; 3]) -> JsResult<J> {
        let j = self.j;
        let m = self.begin(&args[2])?;
        let (result, mut failure, caught) = match self.invoke_manual(s, &m, args).await {
            Ok(value) => (value, j.undefined(), j.undefined()),
            Err(e) => {
                let error = j.caught(e)?;
                let caught = j.record_static(&[
                    ("aborted", j.get_static(&m.signal, "aborted")?),
                    ("empty", j.boolean(j.nullish(&error))),
                ])?;
                (j.null(), error, caught)
            }
        };
        let stamp = self.stamp()?;
        let diagnostic = j.get_static(&self.api, "diagnosticErrorCode")?;
        let code = crate::js_glue::diagnostic_error::code(j, failure.clone(), diagnostic)?;
        let observation = if j.is_undefined(&m.observation) {
            j.undefined()
        } else {
            let obj = j.record_static(&[("mode", j.get_static(&m.observation, "mode")?)])?;
            j.spread(&obj, m.boundary)?;
            obj
        };
        let terminal = j.record_static(&[
            ("traceId", m.trace),
            ("started", m.started),
            ("caught", caught),
            ("code", code),
            ("observation", observation),
        ])?;
        let value = j.record_static(&[
            ("id", m.id),
            ("stamp", stamp),
            ("modelReport", m.report.borrow().clone()),
            ("terminal", terminal),
        ])?;
        let packet = j.get_static(&self.send("commitCompaction", j.object()?, value)?, "value")?;
        if j.truthy(&j.get_static(&packet, "failure")?) {
            failure = self.call("hostError", &[j.get_static(&packet, "failure")?])?;
        }
        let object = j.get_static(&j.global()?, "Object")?;
        let freeze = j.get_static(&object, "freeze")?;
        let output = j.record_static(&[
            ("result", result),
            ("report", j.get_static(&packet, "report")?),
            ("failure", failure),
        ])?;
        j.invoke(&freeze, &object, &[output])
    }
}
