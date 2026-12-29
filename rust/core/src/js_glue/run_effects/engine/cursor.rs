//! One primitive receipt in, one synchronous cursor grant out. No caller
//! objects or callbacks are retained by this port.
use super::{Js, JsResult};
use crate::run_engine::host_plan::codes::{CursorGrant, CursorReceipt};
use crate::run_engine::host_plan::cursor::{Cursor, Grant, Receipt};

pub(super) fn transition<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let [position, op, current, value] = js.read_slots(args, ["1", "2", "3", "4"])?;
    let mut cursor = match js.text(&position) {
        Some(token) => {
            serde_json::from_str::<Cursor>(&token).map_err(|_| js.error("Error", "Invalid read position"))?
        }
        None => Cursor::new(js.truthy(&position)),
    };
    let kind;
    let event = match js.numeric(&op) {
        Some(CursorReceipt::PULL) => Receipt::Pull,
        Some(CursorReceipt::VALUE) => Receipt::Value,
        Some(CursorReceipt::ERROR) => Receipt::Failure,
        Some(CursorReceipt::CLOSE) => Receipt::Interrupt,
        Some(CursorReceipt::PROGRESS) => Receipt::Progress,
        Some(CursorReceipt::TIMEOUT) => Receipt::Timeout,
        Some(CursorReceipt::END) => Receipt::End,
        Some(CursorReceipt::FULL) => Receipt::Full,
        Some(CursorReceipt::REFUSED) => Receipt::Refused,
        Some(CursorReceipt::CHUNK) => {
            kind = js.text(&value);
            Receipt::Chunk(kind.as_deref().unwrap_or_default())
        }
        Some(CursorReceipt::TIMED) => Receipt::Timed,
        Some(CursorReceipt::FILLED) => Receipt::Filled,
        _ => return Err(js.error("Error", "Invalid cursor receipt")),
    };
    let grant = cursor.receive(event, js.truthy(&current));
    let next = serde_json::to_string(&cursor).map_err(|_| js.error("Error", "Invalid read position"))?;
    js.array(&[js.string(&next), js.number(code(grant))])
}

fn code(action: Grant) -> f64 {
    match action {
        Grant::Ignore => CursorGrant::IGNORE,
        Grant::Read => CursorGrant::READ,
        Grant::Wait => CursorGrant::WAIT,
        Grant::Consume => CursorGrant::CONSUME,
        Grant::ConsumeFailure => CursorGrant::CONSUME_FAILURE,
        Grant::Closed => CursorGrant::CLOSED,
        Grant::Buffer => CursorGrant::BUFFER,
        Grant::Late => CursorGrant::LATE,
        Grant::LateFailure => CursorGrant::LATE_FAILURE,
        Grant::Accept => CursorGrant::ACCEPT,
        Grant::Fail => CursorGrant::FAIL,
        Grant::Close => CursorGrant::CLOSE,
        Grant::CloseBuffered => CursorGrant::CLOSE_BUFFERED,
        Grant::CloseFailed => CursorGrant::CLOSE_FAILED,
        Grant::Flush => CursorGrant::FLUSH,
        Grant::Wake => CursorGrant::WAKE,
        Grant::End => CursorGrant::END,
        Grant::Delegate => CursorGrant::DELEGATE,
        Grant::Refuse => CursorGrant::REFUSE,
        Grant::Stamp => CursorGrant::STAMP,
        Grant::Deliver => CursorGrant::DELIVER,
        Grant::Timed => CursorGrant::TIMED,
    }
}
