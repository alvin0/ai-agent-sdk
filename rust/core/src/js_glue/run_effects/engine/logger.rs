//! A binding replaces the callback context. In-flight tools retain the
//! context captured at launch while subsequent tools see the new logger.
use super::{Args, Js, JsResult, Run};

impl<J: Js> Run<J> {
    pub(super) fn setup_logger(&self, bind: bool) -> JsResult<J, ()> {
        let j = self.js;
        let direct = self.get("direct")?;
        if !j.is_undefined(&direct) {
            let [run, conversation] = j.read_slots(&direct, ["runId", "conversationId"])?;
            self.put(
                "logContext",
                &j.record_static(&[("runId", run), ("conversationId", conversation)])?,
            )?;
            if bind {
                let [trace, span, run, conversation, session] = j.read_slots(
                    &direct,
                    ["traceId", "parentSpanId", "runId", "conversationId", "conversationId"],
                )?;
                let correlation = j.record_static(&[
                    ("traceId", trace),
                    ("spanId", span),
                    ("parentSpanId", j.null()),
                    ("runId", run),
                    ("conversationId", conversation),
                    ("sessionId", session),
                ])?;
                self.attach_logger(correlation)?;
            }
        }
        self.put("callbacks", &self.bind(|s, _| s.get("logContext"))?)?;
        self.put("bindRunLogger", &bind_pair!(self, bind_run_logger)?)?;
        self.put("loggerContext", &bind_pair!(self, logger_context)?)
    }
    fn attach_logger(&self, correlation: J::Value) -> JsResult<J, ()> {
        let j = self.js;
        let direct = self.get("direct")?;
        if !j.nullish(&direct) {
            let logger = j.opt_call(&direct, "logger", &[correlation])?;
            let previous = self.get("logContext")?;
            if !j.is_undefined(&logger) && !j.is_undefined(&previous) {
                self.put("logContext", &self.copy(previous, &[("logger", logger.clone())])?)?;
                j.call_static(&self.get("model")?, "bindRunLogger", &[logger])?;
            }
        }
        Ok(())
    }
    fn bind_run_logger(&self, [correlation, ..]: Args<J>) -> JsResult<J> {
        self.attach_logger(correlation)?;
        Ok(self.js.undefined())
    }
    fn logger_context(&self, _: Args<J>) -> JsResult<J> {
        if self.js.is_undefined(&self.opt("logContext", "logger")?) {
            self.js.object()
        } else {
            self.js
                .record_static(&[("logger", self.field("logContext", "logger")?)])
        }
    }
}
