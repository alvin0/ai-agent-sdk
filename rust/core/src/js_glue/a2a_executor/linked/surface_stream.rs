//! The streaming send: reads an A2A event stream through the effect host, admits each event
//! against the reducer's bounds, and folds it into the linked-agent result.

use super::surface::number_text;
use super::{Js, JsResult};
use crate::a2a::Stream;
use std::{cell::RefCell, rc::Rc};

/// The host owns the reader, cancellation and teardown. Only the portable
/// stream accumulator is captured across pulls, never a host value.
pub(super) fn run<J: Js>(js: J, inputs: J::Value, drain: &J::Value, stream: Stream) -> JsResult<J> {
    let state = Rc::new(RefCell::new(stream));
    let reducer = Rc::clone(&state);
    let accept = js.function5(move |[deliver, limits, encoded, value, _]| {
        let size = js
            .utf8_bytes(&encoded)
            .ok_or_else(|| js.error("TypeError", "A2A value is not JSON serializable"))?;
        if let Some(limit) = reducer.borrow_mut().admit(size) {
            let count = number_text(js, &js.get(&limits, limit.field())?)?;
            return Err(js.error("Error", &limit.describe(&count)));
        }
        let snapshot = js.invoke(&deliver, &js.undefined(), &[value])?;
        let snapshot = js
            .text(&snapshot)
            .ok_or_else(|| js.error("TypeError", "A2A value is not JSON serializable"))?;
        reducer
            .borrow_mut()
            .capture(&snapshot)
            .map_err(|error| js.error("Error", &error.to_string()))?;
        Ok(js.undefined())
    })?;
    let finish = js.function(move |[timeout, task, _]| {
        if !js.is_undefined(&timeout) {
            let message = format!("A2A stream teardown exceeded {}ms", number_text(js, &timeout)?);
            return Err(js.error("Error", &message));
        }
        if state.borrow().needs_task() {
            let snapshot = js.invoke(&task, &js.undefined(), &[])?;
            state.borrow_mut().attach(&js.text(&snapshot).unwrap_or_default());
        }
        let finished = state.borrow().finish_json().map_err(|error| js.error("Error", error))?;
        Ok(js.string(&finished))
    })?;
    js.invoke(drain, &js.undefined(), &[inputs, accept, finish])
}
