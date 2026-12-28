use super::{Js, JsResult, Queue, failure};
use crate::js_glue::event_buffer;

impl<J: Js> Queue<J> {
    pub(super) fn delivery(&self, op: Option<&str>, args: &J::Value) -> JsResult<J> {
        let j = self.j;
        let input = j.get_static(args, "3")?;
        match op {
            Some("abort") => self.abort(&input, args),
            Some("seal") => self.seal(&input, args),
            Some("iterator") => self.iterator(input),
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
        let (opening, reading) = crate::run_engine::abort_moment::delivery_turns(!observed && !direct);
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
}
