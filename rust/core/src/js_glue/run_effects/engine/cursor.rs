//! One primitive receipt in, one synchronous cursor grant out. No caller
//! objects or callbacks are retained by this port.
use super::{Js, JsResult};
use crate::run_engine::host_plan::cursor::{Cursor, Grant, Receipt};
use std::cell::Cell;

pub(super) fn open<J: Js>(js: J, attached: bool) -> JsResult<J> {
    let state = Cell::new(Cursor::new(attached));
    js.function(move |[op, current, value]| {
        let kind;
        let event = match js.numeric(&op) {
            Some(1.0) => Receipt::Pull,
            Some(2.0) => Receipt::Value,
            Some(3.0) => Receipt::Failure,
            Some(4.0) => Receipt::Interrupt,
            Some(5.0) => Receipt::Progress,
            Some(6.0) => Receipt::Timeout,
            Some(7.0) => Receipt::End,
            Some(8.0) => Receipt::Full,
            Some(9.0) => Receipt::Refused,
            Some(10.0) => {
                kind = js.text(&value);
                Receipt::Chunk(kind.as_deref().unwrap_or_default())
            }
            Some(11.0) => Receipt::Timed,
            Some(12.0) => Receipt::Filled,
            _ => return Ok(js.number(0.0)),
        };
        let mut cursor = state.get();
        let grant = cursor.receive(event, js.truthy(&current));
        state.set(cursor);
        Ok(js.number(code(grant)))
    })
}

fn code(action: Grant) -> f64 {
    match action {
        Grant::Ignore => 0.0,
        Grant::Read => 1.0,
        Grant::Wait => 2.0,
        Grant::Consume => 3.0,
        Grant::ConsumeFailure => 4.0,
        Grant::Closed => 5.0,
        Grant::Buffer => 6.0,
        Grant::Late => 7.0,
        Grant::LateFailure => 8.0,
        Grant::Accept => 9.0,
        Grant::Fail => 10.0,
        Grant::Close => 11.0,
        Grant::CloseBuffered => 12.0,
        Grant::CloseFailed => 13.0,
        Grant::Flush => 14.0,
        Grant::Wake => 15.0,
        Grant::End => 16.0,
        Grant::Delegate => 17.0,
        Grant::Refuse => 18.0,
        Grant::Stamp => 19.0,
        Grant::Deliver => 20.0,
        Grant::Timed => 21.0,
    }
}
