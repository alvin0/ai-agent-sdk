use super::{Js, JsResult, Queue, failure, rejected};
use crate::js_glue::{callback::bind_callback, event_buffer};

impl<J: Js> Queue<J> {
    pub(super) fn delivery(&self, op: Option<&str>, args: &J::Value) -> JsResult<J> {
        let j = self.j;
        let input = j.get_static(args, "3")?;
        match op {
            Some("awaiting") => self.awaiting(),
            Some("open") => self.open(&input),
            Some("expose") => self.expose(args, input),
            Some("sources") => {
                let sources = self.get("sources")?;
                if !j.is_undefined(&sources) {
                    return j.call_static(&sources, "resolve", &[input]);
                }
                Ok(j.undefined())
            }
            Some("abort") => self.abort(&input, args),
            Some("seal") => self.seal(&input, args),
            Some("iterator") => self.iterator(input),
            Some("observe") => {
                self.set("buffered", &input)?;
                if j.truthy(&j.get_static(&self.events, "attached")?) {
                    let object = j.get_static(&j.global()?, "Object")?;
                    let assign = j.get_static(&object, "assign")?;
                    j.invoke(
                        &assign,
                        &object,
                        &[
                            j.get_static(&self.events, "attached")?,
                            j.record_static(&[("buffered", input)])?,
                        ],
                    )?;
                }
                Ok(j.undefined())
            }
            Some("drain") => {
                if j.truthy(&input) {
                    self.stop(args)?;
                }
                Ok(j.undefined())
            }
            Some("done") => self.done(input),
            Some("window") => self.window(args, &input),
            Some("publish") => {
                let publish = !j.truthy(&self.get("stopped")?);
                if publish {
                    self.notify(j.array(&[input])?)?;
                }
                Ok(j.boolean(publish))
            }
            _ => Err(j.error("Error", "Unknown event queue operation")),
        }
    }

    fn done(&self, input: J::Value) -> JsResult<J> {
        let j = self.j;
        let error = self.get("failure")?;
        if !j.is_undefined(&error) {
            let rejection = event_buffer::drain(j, &j.array(&[input, self.get("stopped")?, error])?)?;
            if j.truthy(&rejection) {
                return Err(j.throw(j.get_static(&rejection, "reason")?));
            }
        }
        Ok(j.undefined())
    }

    fn awaiting(&self) -> JsResult<J> {
        let j = self.j;
        let queue = j.get_static(&self.events, "attached")?;
        if !j.truthy(&queue) {
            return self.reader("has");
        }
        let drained = j.get_static(&queue, "drained")?;
        if !j.truthy(&drained) {
            return Ok(drained);
        }
        Ok(j.boolean(!j.truthy(&j.opt_call_labeled(&queue, ("buffered", "queue.buffered"), &[])?)))
    }

    fn open(&self, wait: &J::Value) -> JsResult<J> {
        let j = self.j;
        let sources = if j.truthy(wait) {
            j.invoke(&self.get("deferred")?, &j.undefined(), &[])?
        } else {
            j.undefined()
        };
        let mut fields = vec![
            ("sources", sources),
            ("readable", j.boolean(true)),
            ("terminalBatch", j.string("null")),
        ];
        for key in ["opened", "disposed", "stopped"] {
            fields.push((key, j.boolean(false)));
        }
        for key in ["published", "closing", "wake", "failure", "buffered"] {
            fields.push((key, j.undefined()));
        }
        for key in [
            "events",
            "controller",
            "sealing",
            "readers",
            "waitsForEnd",
            "observed",
            "windows",
            "handle",
            "iterate",
            "unavailable",
            "AgentRunError",
            "diagnosticErrorCode",
        ] {
            fields.push((key, self.get(key)?));
        }
        j.record_static(&fields)
    }

    fn window(&self, args: &J::Value, batch: &J::Value) -> JsResult<J> {
        let j = self.j;
        let [packet, offset] = j.read_slots(args, ["4", "5"])?;
        if j.truthy(&self.get("stopped")?) || j.numeric(&offset) >= j.numeric(&j.get_static(batch, "length")?) {
            return Ok(j.undefined());
        }
        let published = self.get("published")?;
        let mut pending = 0.;
        if !j.is_undefined(&published) {
            pending = j.numeric(&j.get_static(&published, "length")?).unwrap_or_default();
        }
        let buffered = self.get("buffered")?;
        if !j.is_undefined(&buffered) {
            pending += j
                .numeric(&j.invoke(&buffered, &j.undefined(), &[])?)
                .unwrap_or_default();
        }
        event_buffer::window(j, &j.array(&[packet, offset, j.number(pending)])?)
    }

    fn abort(&self, owner: &J::Value, args: &J::Value) -> JsResult<J> {
        let j = self.j;
        let controller = self.get("controller")?;
        if !j.truthy(&j.get_static(owner, "terminal")?)
            && !j.truthy(&j.get_static(&j.get_static(&controller, "signal")?, "aborted")?)
        {
            let abort = j.get_static(&controller, "abort")?;
            let code = j.invoke(
                &self.get("diagnosticErrorCode")?,
                &j.undefined(),
                &[j.get_static(args, "4")?],
            )?;
            j.invoke(
                &abort,
                &controller,
                &[failure(j, &j.array(&[j.undefined(), code])?, "abortStream")?],
            )?;
        }
        Ok(j.undefined())
    }

    fn seal(&self, owner: &J::Value, args: &J::Value) -> JsResult<J> {
        let j = self.j;
        if !j.truthy(&j.get_static(owner, "terminal")?) {
            self.set("stopped", &j.boolean(true))?;
            let error = failure(j, args, "sealStream")?;
            let sealing = self.get("sealing")?;
            if !j.nullish(&sealing) {
                j.call_static(&sealing, "abort", std::slice::from_ref(&error))?;
            }
            j.call_static(&self.get("controller")?, "abort", &[error])?;
        }
        j.get_static(owner, "report")
    }

    fn iterator(&self, result: J::Value) -> JsResult<J> {
        let j = self.j;
        let message = event_buffer::consumer(j, &j.array(&[self.get("opened")?])?)?;
        if !j.is_undefined(&message) {
            return j.invoke(&self.get("unavailable")?, &j.undefined(), &[message]);
        }
        self.set("opened", &j.boolean(true))?;
        // The runtime forwards these events through one more async iterator.
        let direct = j.is_undefined(&self.get("sealing")?);
        let observed = j.truthy(&self.get("observed")?);
        let (opening, reading) = match (observed, direct) {
            (true, _) => (8.0, 3.0),
            (false, true) => (12.0, 6.0),
            (false, false) => (12.0, 5.0),
        };
        let handoff = j.record_static(&[
            ("start", j.string("step-start")),
            ("opening", j.number(opening)),
            ("delta", j.string("text-delta")),
            ("reading", j.number(reading)),
        ])?;
        j.invoke(
            &self.get("iterate")?,
            &j.undefined(),
            &[self.state.clone(), result, handoff],
        )
    }

    fn settlement(&self, failed: bool) -> JsResult<J> {
        let j = self.j;
        bind_callback(j, &self.state, move |[state, reason, _]| {
            let events = j.get_static(&state, "events")?;
            let queue = Queue { j, state, events };
            if failed {
                queue.set("failure", &j.record_static(&[("reason", reason)])?)?;
            }
            queue.settle(failed)
        })
    }

    fn expose(&self, args: &J::Value, id: J::Value) -> JsResult<J> {
        let j = self.j;
        let [trace, result] = j.read_slots(args, ["4", "5"])?;
        let owner = j.record_static(&[
            ("terminal", j.boolean(false)),
            ("report", j.undefined()),
            ("AgentRunError", self.get("AgentRunError")?),
        ])?;
        let then = j.get_static(&result, "then")?;
        let ok = bind_callback(j, &owner, move |[owner, response, _]| {
            j.set_static(&owner, "terminal", &j.boolean(true))?;
            j.get_static(&response, "report")
        })?;
        let fail = bind_callback(j, &owner, move |[owner, error, _]| {
            j.set_static(&owner, "terminal", &j.boolean(true))?;
            rejected(
                j,
                &j.array(&[j.undefined(), error, j.get_static(&owner, "AgentRunError")?])?,
            )
        })?;
        let report = j.invoke(&then, &result, &[ok, fail])?;
        j.set_static(&owner, "report", &report)?;
        let then = j.get_static(&result, "then")?;
        let settled = j.invoke(&then, &result, &[self.settlement(false)?, self.settlement(true)?])?;
        let snapshots = self.snapshots(&report)?;
        let fields = j.record_static(&[
            ("runId", id),
            ("traceId", trace),
            ("result", result),
            ("report", report),
            ("eventsSettled", settled),
            ("toolSourceSnapshots", snapshots),
        ])?;
        j.invoke(
            &self.get("handle")?,
            &j.undefined(),
            &[self.state.clone(), owner, fields],
        )
    }

    fn snapshots(&self, report: &J::Value) -> JsResult<J> {
        let j = self.j;
        let sources = self.get("sources")?;
        let snapshots = if j.is_undefined(&sources) {
            j.call_static(
                report,
                "then",
                &[j.function(move |[record, _, _]| j.get_static(&record, "toolSourceSnapshots"))?],
            )?
        } else {
            let promise = j.get_static(&sources, "promise")?;
            let then = j.get_static(report, "then")?;
            let resolve = bind_callback(j, &sources, move |[sources, record, _]| {
                let method = j.get_static(&sources, "resolve")?;
                j.invoke(&method, &sources, &[j.get_static(&record, "toolSourceSnapshots")?])
            })?;
            j.invoke(&then, report, &[resolve, j.get_static(&sources, "reject")?])?;
            promise
        };
        j.call_static(&snapshots, "catch", &[j.function(move |_| Ok(j.undefined()))?])?;
        Ok(snapshots)
    }
}
