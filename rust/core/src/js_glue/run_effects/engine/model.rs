//! Stream ownership and settlement. The registry keeps a failed read attached
//! until interruption. Direct adapter failures complete synchronously.
use super::{Args, Js, JsResult, Run};
impl<J: Js> Run<J> {
    pub(super) fn close_model(&self, _: Args<J>) -> JsResult<J> {
        self.host("disposeModel", &[self.take("stream")?, self.get("signal")?])
    }
    pub(super) fn provider_context(&self) -> JsResult<J> {
        let j = self.js;
        let observed = self.get("observed")?;
        if j.is_undefined(&observed) {
            return self.get("context");
        }
        let ctx = self.host("copy", &[self.get("context")?])?;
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
    pub(super) fn begin(&self, [scope, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        if j.truthy(&self.get("observed")?) {
            return Err(j.error("Error", "An observation sequence is already borrowed"));
        }
        let n = j.get_static(&j.get_static(&scope, "lease")?, "nextSequence")?;
        let lease = self.host("observationScope", &[n, j.get_static(&scope, "monotonicOrigin")?])?;
        self.put("observed", &j.record_static(&[("scope", scope), ("lease", lease)])?)?;
        Ok(j.undefined())
    }
    pub(super) fn end(&self, _: Args<J>) -> JsResult<J> {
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
    pub(super) fn logger(&self, [logger, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        if j.is_undefined(&self.get("record")?) {
            self.put("context", &self.copy(self.get("context")?, &[("logger", logger)])?)?;
        }
        Ok(j.undefined())
    }
    fn outcome(&self, key: &str, facts: J::Value) -> JsResult<J> {
        let j = self.js;
        super::super::model::outcome(
            j,
            &j.array(&[j.undefined(), j.string(key), facts, self.parent("host")?])?,
        )
    }
    pub(super) fn close_failure(&self, [id, message, timeout, _]: Args<J>) -> JsResult<J> {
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
    pub(super) fn interrupt(&self, [stamp, timeout, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let mut record = self.get("record")?;
        if j.truthy(&record) {
            record = self.bind(|s, [report, request, ..]| s.account(report, request))?;
        }
        let active = self.get("stream")?;
        let metadata = self.outcome(
            "interrupt",
            j.record_static(&[
                ("marks", self.get("marks")?),
                ("active", active.clone()),
                ("signal", self.get("signal")?),
                ("stamp", stamp.clone()),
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
        )?;
        let unsent = self.take("unsent")?;
        if !j.is_undefined(&unsent) {
            j.extend(&unsent, &[("ended", stamp)])?;
            j.extend(&metadata, &[("modelTiming", unsent)])?;
        }
        let pending = self.take("lastRead")?;
        if j.is_undefined(&pending) {
            return Ok(metadata);
        }
        if j.is_undefined(&active) {
            return self
                .child(&[("metadata", metadata)])?
                .resume(pending, Self::interrupted_read);
        }
        // A direct turn acknowledges the whole packet and has no buffered listener.
        if j.is_undefined(&self.direct("listen")?) {
            return Ok(metadata);
        }
        self.child(&[("pendingRead", pending)])?
            .resume(metadata, Self::closed_cursor)
    }

    // A completed pull can have left the cursor before its receipt returned to the engine.
    fn closed_cursor(&self, [metadata, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let rest = j.get_static(&metadata, "tail")?;
        if j.nullish(&rest) || j.truthy(&j.get_static(&j.get_static(&rest, "unread")?, "length")?) {
            return Ok(metadata);
        }
        // An unresolved provider must never extend teardown.
        let reads = j.array(&[self.take("pendingRead")?, j.undefined()])?;
        let settled = j.call_static(&j.global_value("Promise")?, "race", &[reads])?;
        self.child(&[("metadata", metadata)])?
            .resume(settled, |work, [reply, ..]| {
                let j = work.js;
                let result = work.get("metadata")?;
                let chunks = j.opt_get_static(&reply, "chunks")?;
                if !j.nullish(&chunks) && !j.truthy(&j.get_static(&reply, "eof")?) {
                    j.set_static(&j.get_static(&result, "tail")?, "unread", &chunks)?;
                }
                Ok(result)
            })
    }

    /// A detached read owns the call until accounting finishes. Keep it on the abort receipt.
    fn interrupted_read(&self, [reply, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let metadata = self.get("metadata")?;
        let [report, timing] = j.read_slots(&self.state, ["report", "timing"])?;
        if !j.is_undefined(&report) || !j.is_undefined(&timing) {
            j.extend(&metadata, &[("modelReport", report), ("modelTiming", timing)])?;
            if j.truthy(&j.opt_get_static(&reply, "eof")?) {
                let chunks = j.get_static(&reply, "chunks")?;
                let tail = j.record_static(&[("unread", chunks), ("ended", j.boolean(true))])?;
                j.set_static(&metadata, "tail", &tail)?;
            }
        }
        Ok(metadata)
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
        let value = self.host("copy", &[timing])?;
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
    /// Only terminal or interrupted pulls need the live stream. Report and
    /// accounting promises stay on the JS task until the next receipt.
    pub(super) fn accept_read(&self, [task, value, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let [active, next] = j.read_slots(&task, ["active", "next"])?;
        if j.is_undefined(&active) {
            return Err(j.error("Error", "No model stream is open"));
        }
        let publication = j.get_static(&active, "publication")?;
        if !j.is_undefined(&next) {
            j.write_slot(&task, "next", &j.undefined())?;
            if j.equal(&next, &j.string("record")) {
                self.put("report", &value)?;
                return Ok(j.undefined());
            }
            return self.read_report(&task, &publication, value);
        }
        if !j.equal(&self.get("stream")?, &active) {
            let reason = self.field("signal", "reason")?;
            return Err(if j.nullish(&reason) {
                j.error("Error", "Model stream closed")
            } else {
                j.throw(reason)
            });
        }
        self.end_read(task, active, publication)
    }
    fn end_read(&self, task: J::Value, active: J::Value, publication: J::Value) -> JsResult<J> {
        let j = self.js;
        let [id, reply] = j.read_slots(&task, ["id", "reply"])?;
        let [chunks, eof, error] = j.read_slots(&reply, ["chunks", "eof", "error"])?;
        let registry = j.equal(&j.get_static(&publication, "kind")?, &j.string("registry"));
        if !j.is_undefined(&error) {
            let reason = j.get_static(&error, "reason")?;
            if registry {
                return Err(j.throw(reason));
            }
            j.call_static(&active, "dispose", &[])?;
            let out = self.failure(id, j.get_static(&publication, "timing")?, (reason, chunks))?;
            j.write_slot(&task, "completion", &out)?;
            return Ok(j.undefined());
        }
        let out = self.host("completion", &[j.string("model"), id, chunks, eof])?;
        j.write_slot(&task, "completion", &out)?;
        self.put("stream", &j.undefined())?;
        j.call_static(&active, "dispose", &[])?;
        if registry {
            let report = j.get_static(&j.get_static(&publication, "handle")?, "report")?;
            j.extend(&task, &[("next", j.string("report")), ("pending", report)])?;
            return Ok(j.undefined());
        }
        self.read_report(&task, &publication, j.undefined())
    }
    fn read_report(&self, task: &J::Value, publication: &J::Value, report: J::Value) -> JsResult<J> {
        let j = self.js;
        let pending = self.finish(publication, report, j.undefined())?;
        if j.truthy(&pending) {
            j.extend(task, &[("next", j.string("record")), ("pending", pending)])?;
        }
        Ok(j.undefined())
    }
}
