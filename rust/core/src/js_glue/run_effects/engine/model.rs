//! Stream ownership and settlement. The registry keeps a failed read attached
//! until interruption. Direct adapter failures complete synchronously.
use super::{Args, Js, JsResult, Run};
use crate::js_glue::promise::{Scope, promise};
impl<J: Js> Run<J> {
    pub(super) fn model(&self, own_context: bool) -> JsResult<J> {
        let j = self.js;
        if own_context && !j.is_undefined(&self.get("direct")?) {
            let ctx = self.copy(self.get("context")?, &[])?;
            j.set_static(&ctx, "agentId", &self.direct("agentId")?)?;
            let [run, trace, parent, conversation, session] = j.read_slots(
                &self.get("direct")?,
                ["runId", "traceId", "parentSpanId", "conversationId", "conversationId"],
            )?;
            let correlation = j.record_static(&[
                ("runId", run),
                ("traceId", trace),
                ("spanId", parent),
                ("conversationId", conversation),
                ("sessionId", session),
            ])?;
            j.set_static(&ctx, "correlation", &correlation)?;
            j.set_static(&ctx, "terminalCheckpointOwner", &j.string("agent-run"))?;
            self.put("context", &ctx)?;
        }
        let reports = j.array(&[])?;
        self.put("reports", &reports)?;
        self.put("openedModel", &j.boolean(false))?;
        let port = j.record_static(&[
            ("dispatch", self.bind(Self::dispatch)?),
            ("pull", self.bind(|s, [id, ms, ..]| s.pull(id, ms))?),
            ("reports", reports),
            ("invocationContextForProvider", self.bind(|s, _| s.provider_context())?),
            ("beginObservationScope", bind_pair!(self, begin)?),
            ("takeObservationReceipt", bind_pair!(self, end)?),
            ("bindRunLogger", bind_pair!(self, logger)?),
            ("closeForFailure", self.bind(Self::close_failure)?),
            ("interrupted", bind_pair!(self, interrupt)?),
            (
                "close",
                self.bind(|s, _| s.host("disposeModel", &[s.take("stream")?, s.get("signal")?]))?,
            ),
        ])?;
        self.host("modelView", &[port.clone(), self.state.clone()])?;
        Ok(port)
    }
    pub(super) fn provider_context(&self) -> JsResult<J> {
        let j = self.js;
        let observed = self.get("observed")?;
        if j.is_undefined(&observed) {
            return self.get("context");
        }
        let ctx = self.copy(self.get("context")?, &[])?;
        if !j.is_undefined(&self.direct("observation")?) {
            j.set_static(&ctx, "observation", &self.direct("observation")?)?;
        }
        j.set_static(
            &ctx,
            "correlation",
            &j.get_static(&j.get_static(&observed, "scope")?, "correlation")?,
        )?;
        j.set_static(
            &ctx,
            "scope",
            &j.get_static(&j.get_static(&observed, "lease")?, "scope")?,
        )?;
        Ok(ctx)
    }
    fn begin(&self, [scope, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        if j.truthy(&self.get("observed")?) {
            return Err(j.error("Error", "An observation sequence is already borrowed"));
        }
        let n = j.get_static(&j.get_static(&scope, "lease")?, "nextSequence")?;
        let lease = self.host("observationScope", &[n, j.get_static(&scope, "monotonicOrigin")?])?;
        self.put("observed", &j.record_static(&[("scope", scope), ("lease", lease)])?)?;
        Ok(j.undefined())
    }
    fn end(&self, _: Args<J>) -> JsResult<J> {
        let j = self.js;
        let observed = self.take("observed")?;
        if j.is_undefined(&observed) {
            return Ok(observed);
        }
        let scope = j.get_static(&observed, "scope")?;
        j.record_static(&[
            ("id", j.get_static(&j.get_static(&scope, "lease")?, "id")?),
            (
                "nextSequence",
                j.call_static(&j.get_static(&observed, "lease")?, "close", &[])?,
            ),
        ])
    }
    fn logger(&self, [logger, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        if j.is_undefined(&self.get("record")?) {
            self.put("context", &self.copy(self.get("context")?, &[("logger", logger)])?)?;
        }
        Ok(j.undefined())
    }
    fn outcome(&self, key: &str, facts: J::Value) -> JsResult<J> {
        let j = self.js;
        super::super::model::outcome(j, &j.array(&[j.undefined(), j.string(key), facts, self.get("host")?])?)
    }
    fn close_failure(&self, [id, message, timeout, _]: Args<J>) -> JsResult<J> {
        let j = self.js;
        self.outcome(
            "close",
            j.record_static(&[
                ("active", self.take("stream")?),
                ("id", id),
                ("message", message),
                ("timeout", timeout),
                ("finish", self.bind(|s, [p, r, e, _]| s.finish(&p, r, e))?),
                (
                    "remember",
                    self.bind(|s, [r, ..]| {
                        s.put("report", &r)?;
                        Ok(s.js.undefined())
                    })?,
                ),
            ])?,
        )
    }
    fn interrupt(&self, [stamp, timeout, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let mut record = self.get("record")?;
        if j.truthy(&record) {
            record = self.bind(|s, [report, request, ..]| s.account(report, request))?;
        }
        self.outcome(
            "interrupt",
            j.record_static(&[
                ("active", self.get("stream")?),
                ("signal", self.get("signal")?),
                ("stamp", stamp),
                ("timeout", timeout),
                ("seal", self.direct("sealing")?),
                ("record", record),
                (
                    "detach",
                    self.bind(|s, _| {
                        s.put("stream", &s.js.undefined())?;
                        Ok(s.js.undefined())
                    })?,
                ),
            ])?,
        )
    }
    pub(super) fn note(&self, [timing, chunk, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        if j.is_undefined(&j.get_static(&timing, "firstOutputMs")?)
            && matches!(
                j.text(&j.opt_get_static(&chunk, "type")?).as_deref(),
                Some("text-delta" | "reasoning-delta" | "image-delta" | "tool-call-delta" | "block-end")
            )
        {
            let now = j.call_static(&j.global_value("performance")?, "now", &[])?;
            let start = j.get_static(&j.get_static(&timing, "started")?, "monotonicMs")?;
            j.set_static(
                &timing,
                "firstOutputMs",
                &j.number(j.numeric(&now).unwrap_or(f64::NAN) - j.numeric(&start).unwrap_or(f64::NAN)),
            )?;
        }
        Ok(j.undefined())
    }
    fn remember(&self, report: J::Value) -> JsResult<J> {
        self.js
            .call_static(&self.get("reports")?, "push", std::slice::from_ref(&report))?;
        Ok(report)
    }
    fn account(&self, report: J::Value, request: J::Value) -> JsResult<J> {
        let j = self.js;
        if j.is_undefined(&self.get("record")?) {
            return self.remember(report);
        }
        let task = self.call("record", &[report.clone(), request])?;
        let cb = self
            .child(&[("original", report), ("owner", self.state.clone())])?
            .bind(Self::decision)?;
        j.call_static(&task, "then", &[cb])
    }
    fn decision(&self, [decision, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let required = j.truthy(&j.opt_get_static(&decision, "usageRequired")?);
        let missing = j.truthy(&j.opt_get_static(&decision, "usageUnavailable")?);
        j.set_static(
            &self.get("owner")?,
            "accountingStop",
            &if required {
                j.string("required")
            } else if missing {
                j.string("unavailable")
            } else {
                j.undefined()
            },
        )?;
        let report = j.opt_get_static(&decision, "report")?;
        self.remember(if j.nullish(&report) {
            self.get("original")?
        } else {
            report
        })
    }
    fn timing(&self, timing: J::Value, end: J::Value) -> JsResult<J, ()> {
        let j = self.js;
        let value = self.copy(timing, &[])?;
        j.set_static(
            &value,
            "ended",
            &if j.nullish(&end) {
                self.host("runStamp", &[])?
            } else {
                end
            },
        )?;
        self.put("timing", &value)
    }
    fn finish(&self, publication: &J::Value, report: J::Value, end: J::Value) -> JsResult<J> {
        let j = self.js;
        if j.is_undefined(&report) || !j.equal(&j.get_static(publication, "kind")?, &j.string("registry")) {
            self.timing(j.get_static(publication, "timing")?, end)?;
        } else {
            let settled = self.account(report, j.get_static(publication, "request")?)?;
            if j.is_instance(&settled, &j.global_value("Promise")?)? {
                return Ok(settled);
            }
            self.put("report", &settled)?;
        }
        Ok(j.undefined())
    }
    pub(super) fn failure(&self, id: J::Value, timing: J::Value, (error, chunks): (J::Value, J::Value)) -> JsResult<J> {
        let j = self.js;
        self.put("stream", &j.undefined())?;
        self.timing(timing, j.undefined())?;
        self.outcome(
            "failure",
            j.record_static(&[
                ("id", id),
                ("chunks", chunks),
                ("signal", self.get("signal")?),
                ("error", error),
            ])?,
        )
    }
    pub(super) fn pull(&self, id: J::Value, ms: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = self.state.clone();
        promise(js, move |scope| async move {
            let (pull, frame) = Self { js, state }.begin_pull(ms)?;
            let (frame, reply) = scope.wait_bound(pull, frame).await?;
            Self::complete_pull(js, &scope, (frame, reply), id).await
        })
    }
    fn begin_pull(self, ms: J::Value) -> JsResult<J, (J::Value, J::Value)> {
        let j = self.js;
        let [active, batch, progress] = j.read_slots(&self.state, ["stream", "pullBatch", "pullProgress"])?;
        if j.is_undefined(&active) {
            return Err(j.error("Error", "No model stream is open"));
        }
        let publication = j.get_static(&active, "publication")?;
        let timing = j.get_static(&publication, "timing")?;
        let cursor = j.get_static(&active, "cursor")?;
        let pull = j.call_static(&cursor, "pull", &[batch, progress, j.undefined(), ms])?;
        Ok((pull, j.array(&[self.state, active, publication, timing])?))
    }
    async fn complete_pull(j: J, scope: &Scope<J>, (frame, reply): (J::Value, J::Value), id: J::Value) -> JsResult<J> {
        let [state, active, publication, timing] = j.read_slots(&frame, ["0", "1", "2", "3"])?;
        drop(frame);
        let run = Self { js: j, state };
        let [chunks, eof, error, wait] = j.read_slots(&reply, ["chunks", "eof", "error", "wait"])?;
        drop(reply);
        if !j.equal(&run.get("stream")?, &active) {
            let reason = run.field("signal", "reason")?;
            return Err(if j.nullish(&reason) {
                j.error("Error", "Model stream closed")
            } else {
                j.throw(reason)
            });
        }
        let registry = j.equal(&j.get_static(&publication, "kind")?, &j.string("registry"));
        if !j.is_undefined(&error) {
            if registry {
                return Err(j.throw(j.get_static(&error, "reason")?));
            }
            j.call_static(&active, "dispose", &[])?;
            return run.failure(id, timing, (j.get_static(&error, "reason")?, chunks));
        }
        if j.truthy(&eof) {
            run.put("stream", &j.undefined())?;
            j.call_static(&active, "dispose", &[])?;
            drop(active);
            run.settle_read(scope, publication, registry).await?;
        }
        let out = j.record_static(&[
            ("kind", j.string("model")),
            ("id", id),
            ("chunks", chunks),
            ("eof", eof),
        ])?;
        if !j.is_undefined(&wait) {
            let row = j.record_static(&[(
                "callStartedAt",
                j.get_static(&j.get_static(&timing, "started")?, "monotonicMs")?,
            )])?;
            j.spread(&row, wait)?;
            j.set_static(&out, "wait", &row)?;
        }
        Ok(out)
    }
    async fn settle_read(self, scope: &Scope<J>, publication: J::Value, registry: bool) -> JsResult<J, ()> {
        let j = self.js;
        let (state, publication, report) = if registry {
            let report = j.get_static(&j.get_static(&publication, "handle")?, "report")?;
            let frame = j.array(&[self.state, publication])?;
            let (frame, report) = scope.wait_bound(report, frame).await?;
            let [state, publication] = j.read_slots(&frame, ["0", "1"])?;
            (state, publication, report)
        } else {
            (self.state, publication, j.undefined())
        };
        let run = Self { js: j, state };
        let pending = run.finish(&publication, report, j.undefined())?;
        drop(publication);
        if j.truthy(&pending) {
            let (state, report) = scope.wait_bound(pending, run.state).await?;
            j.write_slot(&state, "report", &report)?;
        }
        Ok(())
    }
}
