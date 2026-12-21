use super::Board;
use crate::{
    io::{
        AbortSignal, Host,
        bridge::{BridgeTask, SyncEffects, callback_error},
    },
    js_json_utf16,
};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};

/// An ordered mutation operates on the latest committed board after the host
/// finishes waiting for the preceding callback. The prepared state stays
/// private until the membership and approval effects have both succeeded.
pub async fn change(
    board: &RefCell<Board>,
    request: Value,
    host: &impl Host,
    signal: &AbortSignal,
) -> Result<Value, Value> {
    // Abort the caller immediately, but wait for the current gate to settle so
    // the next queued mutation cannot overtake a callback that is still running.
    let effects = AbortSignal::default();
    let previous = host
        .call("board.begin", Value::Null, &effects)
        .await
        .map_err(callback_error)?;
    let prepared = board.borrow_mut().apply("prepare", &request)?;
    let task = super::board::field(&prepared, "task");
    let action = if super::board::field(&request, "create") == &Value::Bool(true) {
        &Value::String("create".into())
    } else {
        super::board::field(super::board::field(&request, "input"), "action")
    };
    let change = json!({ "operation": action, "task": task });
    let gated = host
        .call("board.approve", change.clone(), &effects)
        .await
        .map_err(callback_error);
    if let Err(error) = gated {
        board.borrow_mut().discard();
        return Err(error);
    }
    if let Some(reason) = signal.reason() {
        board.borrow_mut().discard();
        return Err(reason);
    }
    board.borrow_mut().apply("commit", &Value::Null)?;
    let event = json!({
        "previous": previous, "after": super::board::field(&prepared, "after"), "change": change,
    });
    // Publication errors cannot roll back committed state.
    let _ = host.call("board.changed", event, &effects).await;
    Ok(super::board::field(&prepared, "result").clone())
}

pub fn task(board: Rc<RefCell<Board>>, request: &str, effects: SyncEffects) -> serde_json::Result<BridgeTask> {
    let request = serde_json::from_str(&js_json_utf16::encode(request))?;
    Ok(BridgeTask::new(effects, move |host, signal| async move {
        change(&board, request, &host, &signal).await
    })
    .with_js_utf16(false))
}

pub fn apply(board: &RefCell<Board>, operation: &str, input: &str) -> serde_json::Result<String> {
    let input = serde_json::from_str(&js_json_utf16::encode(input))?;
    let result = board.borrow_mut().apply(operation, &input);
    Ok(js_json_utf16::decode_with(serde_json::to_string(&result)?, false))
}
