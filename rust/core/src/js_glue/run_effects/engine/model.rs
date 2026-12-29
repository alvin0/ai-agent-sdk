//! Stream ownership and settlement. The registry keeps a failed read attached
//! until interruption. Direct adapter failures complete synchronously.
use super::{Args, Js, JsResult, Run};
impl<J: Js> Run<J> {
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
                ("finish", self.get("finishReport")?),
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
            record = self.get("account")?;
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
}
