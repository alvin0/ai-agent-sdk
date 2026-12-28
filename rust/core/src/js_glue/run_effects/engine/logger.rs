//! A binding replaces the callback context. In-flight tools retain the
//! context captured at launch while subsequent tools see the new logger.
use super::{Args, Js, JsResult, Run};

impl<J: Js> Run<J> {
    pub(super) fn setup_logger(&self) -> JsResult<J, ()> {
        self.attach_logger(root_correlation(self.js, &self.parent("direct")?)?)
    }
    fn attach_logger(&self, correlation: J::Value) -> JsResult<J, ()> {
        let j = self.js;
        let direct = self.parent("direct")?;
        if !j.nullish(&direct) {
            let logger = j.opt_call(&direct, "logger", &[correlation])?;
            let previous = self.get("logContext")?;
            if !j.is_undefined(&logger) && !j.is_undefined(&previous) {
                self.put("logContext", &self.copy(previous, &[("logger", logger.clone())])?)?;
                self.logger([logger, j.undefined(), j.undefined(), j.undefined()])?;
            }
        }
        Ok(())
    }
    /// Tell the log of the run which hooks of the application failed.
    pub(super) fn warn_hooks(&self, [failures, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let logger = self.opt("logContext", "logger")?;
        if !j.is_undefined(&logger) {
            crate::js_glue::iterable::for_each(j, &failures, |failure| {
                let text = j.string("Lifecycle hook failed");
                j.call_static(&logger, "warn", &[text, failure]).map(drop)
            })?;
        }
        Ok(j.undefined())
    }
    pub(super) fn bind_run_logger(&self, [correlation, ..]: Args<J>) -> JsResult<J> {
        self.attach_logger(correlation)?;
        Ok(self.js.undefined())
    }
    pub(super) fn logger_context(&self, _: Args<J>) -> JsResult<J> {
        if self.js.is_undefined(&self.opt("logContext", "logger")?) {
            self.js.object()
        } else {
            self.js
                .record_static(&[("logger", self.field("logContext", "logger")?)])
        }
    }
}

pub(in crate::js_glue) fn root_correlation<J: Js>(j: J, direct: &J::Value) -> JsResult<J> {
    let [trace, span, run, conversation, session] = j.read_slots(
        direct,
        ["traceId", "parentSpanId", "runId", "conversationId", "conversationId"],
    )?;
    j.record_static(&[
        ("traceId", trace),
        ("spanId", span),
        ("parentSpanId", j.null()),
        ("runId", run),
        ("conversationId", conversation),
        ("sessionId", session),
    ])
}
