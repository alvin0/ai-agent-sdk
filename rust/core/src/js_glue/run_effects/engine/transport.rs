//! A direct provider request retains its own physical attempts. Reports are
//! memoized synchronously so repeated end calls share the original object.
use super::{Args, Js, JsResult, Run};
use crate::js_glue::callback::signature;
impl<J: Js> Run<J> {
    pub(super) fn stream_transport(
        &self,
        binding: &J::Value,
        options: J::Value,
        (context, timing): (J::Value, &J::Value),
    ) -> JsResult<J> {
        let j = self.js;
        let [registration, store, state] = j.read_slots(binding, ["registration", "store", "state"])?;
        let runtime = self.host("requireRustRuntime", &[])?;
        let receipt = j.record_static(&[
            ("attempts", j.array(&[])?),
            ("dispatched", j.boolean(false)),
            ("retry", j.get_static(&registration, "retryPolicy")?),
        ])?;
        j.set_static(timing, "transport", &receipt)?;
        let trace = j.opt_get_static(&j.get_static(&context, "correlation")?, "traceId")?;
        let [defaults, max_catalog] = j.read_slots(&state, ["defaults", "maxCatalogBytes"])?;
        let attempt = Run {
            js: j,
            state: j.record_static(&[
                ("host", self.get("host")?),
                ("store", store),
                ("registration", registration),
                ("runtime", runtime),
                ("receipt", receipt),
                ("ordinal", j.number(0.0)),
                ("timing", timing.clone()),
                ("trace", trace),
            ])?,
        };
        let callbacks = attempt.attempt_context(context)?;
        let request = j.record_static(&[
            ("options", options),
            ("defaults", defaults),
            ("maxCatalogBytes", max_catalog),
            ("registration", attempt.bind(|s, _| s.get("registration"))?),
            ("registeredAdapter", attempt.bind(Self::registered_adapter)?),
            ("onDispatch", attempt.bind(Self::dispatched)?),
            ("context", callbacks),
        ])?;
        self.host("streamAdapter", &[request])
    }
    fn registered_adapter(&self, [provider, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        j.opt_get_static(&j.call_static(&self.get("store")?, "get", &[provider])?, "adapter")
    }
    fn dispatched(&self, _: Args<J>) -> JsResult<J> {
        let j = self.js;
        j.write_slot(&self.get("receipt")?, "dispatched", &j.boolean(true))?;
        Ok(j.undefined())
    }
    fn attempt_context(&self, context: J::Value) -> JsResult<J> {
        let j = self.js;
        let out = self.host("copy", &[context])?;
        for key in ["declareProviderAttemptAccounting", "recordProviderRetry"] {
            let callback = j.function(move |_| Ok(j.undefined()))?;
            signature(j, &callback, key, 0)?;
            j.set_static(&out, key, &callback)?;
        }
        let start = self.bind(Self::begin_attempt)?;
        signature(j, &start, "startProviderAttempt", 1)?;
        j.set_static(&out, "startProviderAttempt", &start)?;
        Ok(out)
    }
    fn begin_attempt(&self, [input, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let result = self.create_attempt(&input);
        let (method, arg) = match result {
            Ok(value) => ("resolve", value),
            Err(err) => ("reject", j.caught(err)?),
        };
        j.call_static(&j.global_value("Promise")?, method, &[arg])
    }
    fn create_attempt(&self, input: &J::Value) -> JsResult<J> {
        let j = self.js;
        let origin = j.get_static(input, "origin")?;
        let number = j.number(j.numeric(&self.get("ordinal")?).unwrap_or_default() + 1.0);
        self.put("ordinal", &number)?;
        let started = self.host("runStamp", &[])?;
        let span = self.host("runSpanId", &[])?;
        let id = self.host("runTraceId", &[])?;
        let end = self
            .child(&[
                ("origin", origin),
                ("attemptNumber", number.clone()),
                ("attemptId", id.clone()),
                ("spanId", span.clone()),
                ("started", started),
                ("report", j.undefined()),
            ])?
            .bind(Self::end_attempt)?;
        signature(j, &end, "end", 1)?;
        let freeze = self.live_method("Object", "freeze")?;
        let parent = j.call_static(
            &j.string("00-"),
            "concat",
            &[self.get("trace")?, j.string("-"), span, j.string("-01")],
        )?;
        freeze(j.record_static(&[
            ("attemptNumber", number),
            ("attemptId", id),
            ("traceparent", parent),
            ("end", end),
        ])?)
    }
    fn first_output(&self) -> JsResult<J> {
        let j = self.js;
        let timing = self.get("timing")?;
        if j.is_undefined(&j.get_static(&timing, "firstOutputMs")?) {
            return Ok(j.undefined());
        }
        let start = j.get_static(&j.get_static(&timing, "started")?, "monotonicMs")?;
        let latency = j.get_static(&timing, "firstOutputMs")?;
        Ok(j.number(j.numeric(&start).unwrap_or_default() + j.numeric(&latency).unwrap_or_default()))
    }
    fn end_attempt(&self, [terminal, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let prior = self.get("report")?;
        if j.truthy(&prior) {
            return Ok(prior);
        }
        let first = self.first_output()?;
        let [origin, number, id, span, started] = j.read_slots(
            &self.state,
            ["origin", "attemptNumber", "attemptId", "spanId", "started"],
        )?;
        let packet = self.live_method("JSON", "stringify")?(j.record_static(&[
            ("origin", origin),
            ("attemptNumber", number),
            ("attemptId", id),
            ("spanId", span),
            ("started", started),
            ("ended", self.host("runStamp", &[])?),
            ("first", first),
            ("terminal", terminal),
        ])?)?;
        let parse = self.live_method("JSON", "parse")?;
        let row = j.call_static(&self.get("runtime")?, "transportAttempt", &[packet])?;
        let report = self.host("deepFreeze", &[parse(row)?])?;
        self.put("report", &report)?;
        j.call_static(
            &self.field("receipt", "attempts")?,
            "push",
            std::slice::from_ref(&report),
        )?;
        Ok(report)
    }
}
