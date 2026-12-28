//! Fence late reads and start at most one iterator operation. JS owns every
//! live value. Only counts and the outstanding-read state cross callbacks.
//! Once the first output is timed, JS reads a pull by itself and reports its
//! limit, end, failure, timer or silence. Rust settles the pull exactly once.
use super::{Js, JsResult};
use std::cell::Cell;

#[derive(Clone, Copy, PartialEq, Default)]
enum Read {
    #[default]
    Idle,
    Pending,
    Value,
    Error,
}

#[derive(Default)]
struct Cursor {
    read: Cell<Read>,
    closed: Cell<bool>,
    waiting: Cell<bool>,
    delegated: Cell<bool>,
    limit: Cell<f64>,
    timed: Cell<bool>,
    /// The first model output has its timestamp, or no one asked for it.
    noted: Cell<bool>,
}
pub(super) fn open<J: Js>(js: J, attached: bool) -> JsResult<J> {
    let state = Cursor {
        noted: Cell::new(!attached),
        ..Cursor::default()
    };
    js.function5(move |[host, op, value, current, timing]| {
        let cursor = Pull {
            attached,
            js,
            host,
            current,
            timing,
            state: &state,
        };
        // Untagged deliveries are successful reads. Avoid decoding a string per chunk.
        if js.is_undefined(&op) {
            if state.closed.get() {
                cursor.keep(&value)?;
                js.write_slot(&cursor.host, "late", &value)?;
            } else {
                cursor.wake("read", value)?;
            }
        } else {
            cursor.drive(js.text(&op).as_deref().unwrap_or_default(), value)?;
        }
        Ok(js.undefined())
    })
}
struct Pull<'a, J: Js> {
    js: J,
    attached: bool,
    host: J::Value,
    current: J::Value,
    timing: J::Value,
    state: &'a Cursor,
}
impl<J: Js> Pull<'_, J> {
    fn note(&self, task: &J::Value, result: &J::Value) -> JsResult<J> {
        let j = self.js;
        if !self.attached {
            return j.call_static(task, "deliver", std::slice::from_ref(result));
        }
        let chunk = j.get_static(result, "value")?;
        if !j.is_undefined(&j.get_static(&self.timing, "firstOutputMs")?) {
            self.state.noted.set(true);
        } else if matches!(
            j.text(&j.opt_get_static(&chunk, "type")?).as_deref(),
            Some("text-delta" | "reasoning-delta" | "image-delta" | "tool-call-delta" | "block-end")
        ) {
            let now = self.now()?;
            let start = j.get_static(&j.get_static(&self.timing, "started")?, "monotonicMs")?;
            j.set_static(
                &self.timing,
                "firstOutputMs",
                &j.number(j.numeric(&now).unwrap_or(f64::NAN) - j.numeric(&start).unwrap_or(f64::NAN)),
            )?;
            self.state.noted.set(true);
        }
        Ok(j.undefined())
    }
    /// No pull takes this chunk now. The first output of the call has its time all the same.
    fn keep(&self, result: &J::Value) -> JsResult<J, ()> {
        if self.state.noted.get() || self.js.truthy(&self.js.get_static(result, "done")?) {
            return Ok(());
        }
        self.note(&self.current, result).map(drop)
    }
    fn now(&self) -> JsResult<J> {
        self.js.call_static(&self.host, "now", &[])
    }
    fn wake(&self, op: &str, value: J::Value) -> JsResult<J, ()> {
        let j = self.js;
        let s = self.state;
        let failed = op == "error";
        if s.waiting.get() {
            s.read.set(Read::Idle);
            self.accept(self.current.clone(), value, failed)?;
        } else {
            s.read.set(if failed { Read::Error } else { Read::Value });
            if !failed {
                self.keep(&value)?;
            }
            j.write_slot(&self.host, "buffered", &value)?;
        }

        Ok(())
    }
    fn drive(&self, op: &str, value: J::Value) -> JsResult<J, ()> {
        let j = self.js;
        let s = self.state;
        self.reclaim()?;
        if op == "pull" {
            return self.start(value);
        }
        if s.closed.get() {
            if op == "error" {
                self.fail_late(value)?;
            }
            return Ok(());
        }
        match op {
            "close" => return self.close(value),
            "read" | "error" => {
                return self.wake(op, value);
            }
            "end" | "full" => {
                s.read.set(Read::Idle);
                self.finish(value, op == "end", None)?;
                if op == "full" && self.attached && s.noted.get() {
                    s.delegated.set(true);
                    j.write_slot(&self.host, "delegated", &j.boolean(true))?;
                }
                return Ok(());
            }
            "refused" => {
                s.read.set(Read::Idle);
                return self.refuse(&self.current, &j.get_static(&value, "reason")?);
            }
            "progress" | "timeout" if s.waiting.get() && j.equal(&value, &self.current) => {
                if op == "timeout" {
                    j.set_static(&j.get_static(&value, "wait")?, "wakeAt", &self.now()?)?;
                }
                return self.finish(value, false, None);
            }
            _ => (),
        }
        Ok(())
    }
    /// After the first timed output, the host can fulfill subsequent reads.
    /// An interruption, timer or exceptional reply returns the outstanding read.
    fn reclaim(&self) -> JsResult<J, ()> {
        let j = self.js;
        if self.state.delegated.replace(false) {
            j.write_slot(&self.host, "delegated", &j.boolean(false))?;
            if !j.is_undefined(&self.current) {
                self.state.waiting.set(true);
                self.state.read.set(Read::Pending);
                self.state
                    .timed
                    .set(!j.is_undefined(&j.get_static(&self.current, "wait")?));
            }
        }
        Ok(())
    }
    fn fail_late(&self, error: J::Value) -> JsResult<J, ()> {
        let late = self.js.record_static(&[("error", error)])?;
        self.js.write_slot(&self.host, "late", &late)
    }
    /// The chunks of an open pull stay with the host for the interruption. The
    /// iterator still owes the reply to its last read.
    fn close(&self, reason: J::Value) -> JsResult<J, ()> {
        let j = self.js;
        self.state.closed.set(true);
        j.write_slot(&self.host, "interrupted", &reason)?;
        let buffered = j.get_static(&self.host, "buffered")?;
        j.write_slot(&self.host, "buffered", &j.undefined())?;
        match self.state.read.get() {
            Read::Value => j.write_slot(&self.host, "late", &buffered)?,
            Read::Error => self.fail_late(buffered)?,
            Read::Idle | Read::Pending => (),
        }
        if self.state.waiting.get() {
            j.write_slot(&self.host, "unread", &j.get_static(&self.current, "chunks")?)?;
            self.finish(self.current.clone(), true, Some(reason))?;
        }
        Ok(())
    }
    fn start(&self, task: J::Value) -> JsResult<J, ()> {
        let j = self.js;
        let s = self.state;
        if s.closed.get() {
            let result = j.record_static(&[
                ("chunks", j.array(&[])?),
                ("eof", j.boolean(true)),
                ("error", j.get_static(&self.host, "interrupted")?),
            ])?;
            return j.call_static(&task, "resolve", &[result]).map(drop);
        }
        let [limit, ms] = j.read_slots(&task, ["limit", "waitMs"])?;
        s.limit.set(j.numeric(&limit).unwrap_or(f64::NAN));
        s.timed.set(!j.is_undefined(&ms));
        s.waiting.set(true);
        j.write_slot(&self.host, "current", &task)?;
        if s.timed.get() {
            j.extend(&task, &[("wait", j.record_static(&[("openedAt", self.now()?)])?)])?;
            j.call_static(&task, "arm", &[])?;
        }
        if s.noted.get() {
            j.set_static(&task, "direct", &j.boolean(true))?;
        }
        match s.read.get() {
            Read::Idle => self.next(),
            Read::Pending => Ok(()),
            buffered => {
                s.read.set(Read::Idle);
                let value = j.get_static(&self.host, "buffered")?;
                j.write_slot(&self.host, "buffered", &j.undefined())?;
                self.accept(task, value, buffered == Read::Error)
            }
        }
    }
    fn next(&self) -> JsResult<J, ()> {
        self.state.read.set(Read::Pending);
        self.js.call_static(&self.host, "next", &[]).map(drop)
    }
    fn release(&self, task: &J::Value) -> JsResult<J, ()> {
        let j = self.js;
        self.state.waiting.set(false);
        if self.state.timed.get() {
            j.call_static(task, "cancel", &[])?;
        }
        j.write_slot(&self.host, "current", &j.undefined())
    }
    fn refuse(&self, task: &J::Value, error: &J::Value) -> JsResult<J, ()> {
        self.release(task)?;
        self.js
            .call_static(task, "reject", std::slice::from_ref(error))
            .map(drop)
    }
    fn finish(&self, task: J::Value, eof: bool, error: Option<J::Value>) -> JsResult<J, ()> {
        let j = self.js;
        self.release(&task)?;
        let result = j.record_static(&[("chunks", j.get_static(&task, "chunks")?), ("eof", j.boolean(eof))])?;
        if let Some(reason) = error {
            j.extend(&result, &[("error", reason.clone())])?;
        }
        if !eof && self.state.timed.get() {
            j.extend(&result, &[("wait", j.get_static(&task, "wait")?)])?;
        }
        j.call_static(&task, "resolve", &[result]).map(drop)
    }
    fn accept(&self, task: J::Value, result: J::Value, failed: bool) -> JsResult<J, ()> {
        let j = self.js;
        let s = self.state;
        if s.timed.get() {
            j.set_static(&j.get_static(&task, "wait")?, "lastReadAt", &self.now()?)?;
        }
        if failed {
            return self.finish(task, true, Some(result));
        }
        if j.truthy(&j.get_static(&result, "done")?) {
            return self.finish(task, true, None);
        }
        if let Err(error) = self.note(&task, &result) {
            return self.refuse(&task, &j.caught(error)?);
        }
        let length = j.call_static(&task, "append", &[result])?;
        if j.numeric(&length) == Some(s.limit.get()) {
            return self.finish(task, false, None);
        }
        if s.noted.get() {
            j.set_static(&task, "direct", &j.boolean(true))?;
        }
        self.next()?;
        j.call_static(&task, "check", &[])?;
        Ok(())
    }
}
