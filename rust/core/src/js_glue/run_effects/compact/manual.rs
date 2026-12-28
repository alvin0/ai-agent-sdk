use super::{Host, Js, JsResult, Rc, RefCell, Scope, observed::Observed};

struct Manual<J: Js> {
    id: J::Value,
    trace: J::Value,
    started: J::Value,
    observation: J::Value,
    boundary: J::Value,
    signal: J::Value,
    configuration: J::Value,
    /// The error of the skills, which came before the run.
    refused: J::Value,
    correlation: J::Value,
    report: Rc<RefCell<J::Value>>,
    observed: Observed<J>,
    /// A runtime asks for the compaction, which makes it a run of its own.
    owned: bool,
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
        let [signal, configuration, refused] = j.read_slots(context, ["signal", "configuration", "refused"])?;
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
        let owned = !j.is_undefined(&configuration);
        let observer = if owned && !j.is_undefined(&observation) {
            self.call("runObservationEffects", std::slice::from_ref(&observation))?
        } else {
            j.undefined()
        };
        Ok(Manual {
            observed: Observed {
                h: self.clone(),
                id: id.clone(),
                observer,
                logger: Rc::new(RefCell::new(j.undefined())),
            },
            owned,
            id,
            trace,
            started,
            observation,
            boundary,
            signal,
            configuration,
            refused,
            correlation,
            report: Rc::new(RefCell::new(j.undefined())),
        })
    }
    /// Open the run. Its observer decides where it belongs, and its log follows.
    async fn open_manual(&self, s: &Scope<J>, m: &mut Manual<J>) -> JsResult<J, ()> {
        let j = self.j;
        if !m.owned {
            return Ok(());
        }
        let mut opening = vec![("traceId", m.trace.clone())];
        if !j.is_undefined(&m.observed.observer) {
            let start = [
                m.observation.clone(),
                j.get_static(&self.options()?, "observationResource")?,
                j.get_static(&j.get_static(&self.owner, "definition")?, "id")?,
                j.get_static(&self.owner, "conversationId")?,
            ];
            opening.push(("observation", self.call("observationStart", &start)?));
        }
        if !j.is_undefined(&m.refused) {
            opening.push(("skills", self.refusal(m)?));
        }
        let open = j.record_static(&[("open", j.record_static(&opening)?)])?;
        let heard = m.observed.tell(s, vec![("manual", open)]).await?;
        let root = j.get_static(&heard, "root")?;
        if !j.nullish(&root) {
            m.trace = j.get_static(&root, "traceId")?;
            m.correlation = root;
        }
        let logger = j.get_static(&m.configuration, "logger")?;
        if !j.is_undefined(&logger) {
            let logger = j.invoke(&logger, &m.configuration, std::slice::from_ref(&m.correlation))?;
            m.observed.logger.replace(logger);
        }
        Ok(())
    }
    fn refusal(&self, m: &Manual<J>) -> JsResult<J> {
        let j = self.j;
        let mut fields = vec![("aborted", j.get_static(&m.signal, "aborted")?)];
        if !j.is_undefined(&m.observed.observer) {
            let error = j.get_static(&m.refused, "error")?;
            fields.push(("error", self.call("safeErrorRecord", &[error])?));
        }
        j.record_static(&fields)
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
        if !m.owned {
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
        let logger = m.observed.logger.borrow().clone();
        if !j.is_undefined(&logger) {
            fields.push(("logger", logger));
        }
        fields.push(("terminalCheckpointOwner", j.get_static(enabled, "owner")?));
        j.record_static(&fields)
    }
    async fn invoke_manual(&self, s: &Scope<J>, m: &Manual<J>, [input, tools, ctx]: [J::Value; 3]) -> JsResult<J> {
        let j = self.j;
        if !j.is_undefined(&m.refused) {
            return Err(j.throw(j.get_static(&m.refused, "error")?));
        }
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
        let context = self.context(m, &enabled)?;
        let mut delivery = vec![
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
        ];
        if m.owned {
            delivery.push(("runId", m.id.clone()));
            delivery.push(("hear", m.observed.hearing()?));
        }
        if !j.is_undefined(&m.observed.observer) {
            delivery.push(("effects", m.observed.effects(context.clone())?));
        }
        delivery.push(("context", context));
        s.wait_result(self.clone().run(policy, m.signal.clone(), j.record_static(&delivery)?))
            .await
    }
    /// What the engine must know of an error to report it.
    fn caught(&self, m: &Manual<J>, error: &J::Value) -> JsResult<J> {
        let j = self.j;
        let mut fields = vec![("empty", j.boolean(j.nullish(error)))];
        if !j.is_undefined(&m.observed.observer) {
            fields.push(("error", self.call("safeErrorRecord", std::slice::from_ref(error))?));
        }
        j.record_static(&fields)
    }
    pub(super) async fn manual(&self, s: &Scope<J>, args: [J::Value; 3]) -> JsResult<J> {
        let j = self.j;
        let mut m = self.begin(&args[2])?;
        self.open_manual(s, &mut m).await?;
        let (result, mut failure, caught) = match self.invoke_manual(s, &m, args).await {
            Ok(value) => (value, j.undefined(), j.undefined()),
            Err(e) => {
                let error = j.caught(e)?;
                let caught = self.caught(&m, &error)?;
                (j.null(), error, caught)
            }
        };
        let aborted = j.get_static(&m.signal, "aborted")?;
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
            ("aborted", aborted),
            ("caught", caught),
            ("code", code),
            ("observation", observation),
        ])?;
        let report = m.report.borrow().clone();
        let ending = vec![("modelReport", report), ("terminal", terminal)];
        let packet = m.observed.tell(s, ending).await?;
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
