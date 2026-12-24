use super::{Js, JsResult, number_or, promise::Deferred};
use crate::accounting::{event_buffer::EventBuffer, is_safe_integer};
use std::{cell::RefCell, collections::VecDeque, rc::Rc};

pub(super) fn open<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    create(
        js,
        [
            number_or(js, js.get_static(args, "0")?, 100_000.0),
            number_or(js, js.get_static(args, "1")?, 16.0 * 1024.0 * 1024.0),
        ],
        js.get_static(args, "2")?,
    )
}

fn create<J: Js>(js: J, limits: [J::Value; 2], error: J::Value) -> JsResult<J> {
    let buffer = Buffer::new(js, limits, error)?;
    let push = Rc::clone(&buffer);
    let close = Rc::clone(&buffer);
    let fail = Rc::clone(&buffer);
    let stop = Rc::clone(&buffer);
    let poll = Rc::clone(&buffer);
    js.record_static(&[
        ("push", js.function(move |[value, _, _]| push.push(value))?),
        ("close", js.function(move |_| close.close(false))?),
        ("fail", js.function(move |[error, _, _]| fail.fail(error))?),
        ("stop", js.function(move |_| stop.close(true))?),
        ("poll", js.function(move |_| poll.poll())?),
        ("take", js.function(move |_| buffer.take())?),
    ])
}

struct State<J: Js> {
    admission: EventBuffer,
    values: VecDeque<J::Value>,
    waiters: Vec<J::Value>,
    failure: J::Value,
}

pub(super) struct Buffer<J: Js> {
    js: J,
    error: J::Value,
    state: RefCell<State<J>>,
}

impl<J: Js> Buffer<J> {
    fn new(js: J, [events, bytes]: [J::Value; 2], error: J::Value) -> JsResult<J, Rc<Self>> {
        let events = limit(js, &events, "maxEvents", 100_000.0)?;
        let bytes = limit(js, &bytes, "maxBytes", 16_777_216.0)?;
        Ok(Rc::new(Self {
            js,
            error,
            state: RefCell::new(State {
                admission: EventBuffer::new(events, bytes),
                values: VecDeque::new(),
                waiters: Vec::new(),
                failure: js.undefined(),
            }),
        }))
    }

    pub(super) fn push(&self, value: J::Value) -> JsResult<J> {
        let js = self.js;
        match self.state.borrow().admission.push_state() {
            2 => return Ok(js.undefined()),
            1 => return Err(js.error("Error", "run event buffer is closed")),
            _ => {}
        }
        let bytes = match js.call_static(&js.global_value("JSON")?, "stringify", std::slice::from_ref(&value)) {
            Ok(text) => js.utf8_bytes(&text).unwrap_or_default(),
            Err(error) => {
                js.caught(error)?;
                return Err(self.limit_error("public run event is not lossless JSON")?);
            }
        };
        // JSON serialization can reenter the buffer. Recheck the live byte
        // and event limits once the callback has returned.
        let accepted = {
            let mut state = self.state.borrow_mut();
            let accepted = state.admission.enqueue(bytes);
            if accepted {
                state.values.push_back(value);
            }
            accepted
        };
        if !accepted {
            return Err(self.limit_error("public run event buffer exceeded its resource limit")?);
        }
        self.notify()
    }

    fn limit_error(&self, message: &str) -> JsResult<J, J::Error> {
        let js = self.js;
        let value = js.construct(&self.error, &[js.string(message), js.string("LEDGER_LIMIT_EXCEEDED")])?;
        Ok(js.throw(value))
    }

    pub(super) fn close(&self, discard: bool) -> JsResult<J> {
        {
            let mut state = self.state.borrow_mut();
            state.admission.close(discard);
            if discard {
                state.values.clear();
            }
        }
        self.notify()
    }

    pub(super) fn fail(&self, failure: J::Value) -> JsResult<J> {
        self.state.borrow_mut().failure = failure;
        self.close(false)
    }

    fn notify(&self) -> JsResult<J> {
        let js = self.js;
        let waiters = std::mem::take(&mut self.state.borrow_mut().waiters);
        for resolve in waiters {
            js.invoke(&resolve, &js.undefined(), &[])?;
        }
        Ok(js.undefined())
    }

    fn poll(&self) -> JsResult<J> {
        let js = self.js;
        match self.read()? {
            Some(QueueItem::Event(value)) => self.item(value, false),
            Some(QueueItem::End) => self.item(js.undefined(), true),
            None => Ok(js.undefined()),
        }
    }

    fn read(&self) -> JsResult<J, Option<QueueItem<J::Value>>> {
        let js = self.js;
        let (result, value, failure) = {
            let mut state = self.state.borrow_mut();
            let result = state.admission.take();
            let value = (result == 1).then(|| state.values.pop_front()).flatten();
            (result, value, state.failure.clone())
        };
        if let Some(value) = value {
            return Ok(Some(QueueItem::Event(value)));
        }
        if !js.is_undefined(&failure) {
            return Err(js.throw(failure));
        }
        Ok((result == 2).then_some(QueueItem::End))
    }

    fn take(self: &Rc<Self>) -> JsResult<J> {
        let js = self.js;
        match self.poll() {
            Ok(item) if !js.is_undefined(&item) => {
                return js.call_static(&js.global_value("Promise")?, "resolve", &[item]);
            }
            Err(error) => {
                return js.call_static(&js.global_value("Promise")?, "reject", &[js.caught(error)?]);
            }
            _ => {}
        }
        let wait = Deferred::new(js)?;
        let buffer = Rc::clone(self);
        let pull = js.function(move |_| buffer.take())?;
        self.state.borrow_mut().waiters.push(wait.resolve);
        js.call_static(&wait.promise, "then", &[pull])
    }

    fn item(&self, value: J::Value, done: bool) -> JsResult<J> {
        let js = self.js;
        js.record_static(&[("done", js.boolean(done)), ("value", value)])
    }
}

pub(super) enum QueueItem<V> {
    Event(V),
    End,
}

fn limit<J: Js>(js: J, value: &J::Value, name: &str, fallback: f64) -> JsResult<J, f64> {
    if js.is_undefined(value) {
        return Ok(fallback);
    }
    js.numeric(value)
        .filter(|size| *size >= 1.0 && is_safe_integer(*size))
        .ok_or_else(|| js.error("RangeError", &format!("{name} must be a positive safe integer")))
}

/// Consume one reader receipt for a constrained publication. The engine's
/// prefix table already accounts for exact public widths and prior frames.
/// Return the entire next writable slice, or settle the Rust failure record.
pub(super) fn window<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let packet = js.get_static(args, "0")?;
    let admission = js.get_static(&packet, "eventAdmission")?;
    let reads = js.get_static(&admission, "reads")?;
    let number = |object: &J::Value, key| {
        js.numeric(&js.get_static(object, key)?)
            .ok_or_else(|| js.error("TypeError", "Invalid delivery receipt"))
    };
    let start = number(args, "1")?;
    let taken = number(&admission, "prior")? + start - number(args, "2")?;
    let length = number(&reads, "length")?;
    let mut end = start;
    while end < length {
        let needed = js.get(&reads, &end.to_string())?;
        if js.numeric(&needed).is_none_or(|n| n > taken) {
            break;
        }
        end += 1.0;
    }
    if end > start {
        return js.call_static(
            &js.get_static(&packet, "events")?,
            "slice",
            &[js.number(start), js.number(end)],
        );
    }
    let response = js.get_static(&packet, "response")?;
    if js.is_undefined(&response) {
        js.set_static(
            &packet,
            "deliveryAbort",
            &js.record_static(&[("eventBufferOverflow", js.boolean(true))])?,
        )?;
    } else {
        js.set_static(&response, "report", &js.get_static(&admission, "report")?)?;
        js.set_static(
            &packet,
            "failure",
            &js.record_static(&[("kind", js.string("event-buffer-overflow"))])?,
        )?;
    }
    Ok(js.undefined())
}

// Consumer admission is synchronous, but the rejection belongs to the
// returned iterator's first pull, not the call to Symbol.asyncIterator.
pub(super) fn consumer<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    if js.truthy(&js.get_static(args, "0")?) {
        Ok(js.string("an agent run handle can only be iterated once"))
    } else {
        Ok(js.undefined())
    }
}

pub(super) fn closing<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let queue = js.get_static(args, "1")?;
    if js.truthy(&js.get_static(args, "0")?) {
        return Ok(queue);
    }
    let event = js.get_static(args, "2")?;
    if js.is_undefined(&queue) {
        return js.array(&[event]);
    }
    js.call_static(&queue, "push", &[event])?;
    Ok(queue)
}

// The retained queue can outlive the underlying run. Drain any encoded
// tail before the closing events. Return the original JS batch by identity.
pub(super) fn tail<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let batch = js.get_static(args, "0")?;
    let closing = js.get_static(args, "1")?;
    if js.equal(&batch, &js.string("null")) && !js.is_undefined(&closing) {
        return Ok(closing);
    }
    Ok(batch)
}

pub(super) fn drain<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    if js.truthy(&js.get_static(args, "0")?) || js.truthy(&js.get_static(args, "1")?) {
        return Ok(js.undefined());
    }
    // Return the envelope: even undefined is a valid rejection reason.
    js.get_static(args, "2")
}
