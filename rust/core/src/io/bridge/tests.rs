use super::{BridgeTask, Effect, SyncEffects, TaskResult, call_host, sse_collect};
use crate::io::{ByteStream, Host, HostError, HttpRequest, LogLevel, Value};
use serde_json::json;
use std::{cell::Cell, future::poll_fn, rc::Rc, task::Poll};

fn sync() -> SyncEffects {
    SyncEffects {
        now: Box::new(|| 100.0),
        monotonic: Box::new(|| 42.0),
        random: Box::new(|output| {
            output.fill(7);
            Ok(())
        }),
        log: Box::new(|_, _| {}),
    }
}

fn result<T>(result: Result<T, HostError>) -> Result<T, Value> {
    result.map_err(|error| match error {
        HostError::Aborted(reason) | HostError::Callback(reason) => reason,
        error => json!(error.to_string()),
    })
}

#[test]
fn ordered_ops_and_out_of_order_completions() {
    let mut task = BridgeTask::new(sync(), |host, signal| async move {
        let mut first = std::pin::pin!(host.call("first", json!({ "x": 1 }), &signal));
        let mut second = std::pin::pin!(host.sleep(6, &signal));
        let mut called = None;
        let mut slept = None;
        poll_fn(|cx| {
            if called.is_none()
                && let Poll::Ready(value) = first.as_mut().poll(cx)
            {
                called = Some(value);
            }
            if slept.is_none()
                && let Poll::Ready(value) = second.as_mut().poll(cx)
            {
                slept = Some(value);
            }
            match (&slept, &called) {
                (Some(sleep), Some(call)) => Poll::Ready(result(sleep.clone()).and_then(|()| result(call.clone()))),
                _ => Poll::Pending,
            }
        })
        .await
    });

    let step = task.poll();
    assert_eq!(step.done, None);
    assert_eq!(
        serde_json::to_value(step.ops).ok(),
        Some(json!([
            { "id": 0, "kind": "call", "payload": { "callback": "first", "value": { "x": 1 } } },
            { "id": 1, "kind": "sleep", "payload": { "ms": 6 } }
        ]))
    );
    task.complete_json(1, Value::Null);
    task.complete_json(100, json!("unknown id"));
    let pending = task.poll();
    assert!(pending.ops.is_empty());
    assert!(pending.done.is_none());
    task.complete_json(0, json!("first result"));
    task.complete_json(0, json!("duplicate"));
    assert_eq!(task.poll().done, Some(Ok(json!("first result"))));
    assert!(task.poll().done.is_none());
}

#[test]
fn emit_waits_for_acknowledgment_before_issuing_more_work() {
    let mut task = BridgeTask::new(sync(), |host, signal| async move {
        result(host.emit(json!("a"), &signal).await)?;
        result(host.emit(json!("b"), &signal).await)?;
        Ok(Value::Null)
    });
    for (id, value) in [(0, "a"), (1, "b")] {
        let step = task.poll();
        assert_eq!(step.done, None);
        assert!(matches!(step.ops.as_slice(), [op] if op.id == id &&
            matches!(&op.effect, Effect::Emit(value_json) if *value_json == json!(value))));
        assert!(task.poll().ops.is_empty());
        task.complete_json(id, Value::Null);
    }
    assert_eq!(task.poll().done, Some(Ok(Value::Null)));
}

#[test]
fn cancellation_ignores_late_completions_without_aborting_root() {
    let mut task = BridgeTask::new(sync(), |host, signal| async move {
        let first = result(host.call("cancel", Value::Null, &signal).await);
        assert_eq!(first, Err(Value::Null));
        assert!(!signal.is_aborted());
        result(host.call("fail", Value::Null, &signal).await)
    });
    assert_eq!(task.poll().ops.len(), 1);
    task.cancel(0);
    task.complete_json(0, json!("too late"));
    let step = task.poll();
    assert!(matches!(step.ops.as_slice(), [abort, call]
        if abort.id == 0 && matches!(abort.effect, Effect::Abort(Value::Null))
        && call.id == 1 && matches!(call.effect, Effect::Call { .. })));
    task.fail(1, json!({"message": "callback failure"}));
    assert_eq!(task.poll().done, Some(Err(json!({"message": "callback failure"}))));
}

#[test]
fn root_abort_preserves_first_reason_and_notifies_pending_operations_once() {
    let mut task = BridgeTask::new(sync(), |host, signal| async move {
        result(host.sleep(10, &signal).await)?;
        Ok(Value::Null)
    });
    assert_eq!(task.poll().ops.len(), 1);
    task.complete_json(0, Value::Null);
    let reason = json!({"handle": 17, "name": "AbortError", "message": "first", "code": "CANCEL"});
    task.abort(reason.clone());
    task.abort(json!("second"));
    let step = task.poll();
    assert_eq!(step.done, Some(Err(reason.clone())));
    assert!(matches!(step.ops.as_slice(), [op] if op.id == 0
        && matches!(&op.effect, Effect::Abort(payload) if *payload == reason)));
    assert!(task.poll().ops.is_empty());
}

#[test]
fn abort_before_poll_prevents_io() {
    let mut task = BridgeTask::new(sync(), |host, signal| async move {
        result(host.call("unused", Value::Null, &signal).await)
    });
    task.abort(json!("early"));
    let step = task.poll();
    assert_eq!(step.done, Some(Err(json!("early"))));
    assert!(step.ops.is_empty());
}

#[test]
fn fetch_completes_read_with_bytes_and_eof_then_releases_body() {
    let mut task = BridgeTask::new(sync(), |host, signal| async move {
        let response = result(
            host.fetch(
                HttpRequest {
                    method: "POST".into(),
                    url: "https://fixture.test/".into(),
                    headers: vec![],
                    body: Some(vec![0, 255]),
                },
                &signal,
            )
            .await,
        )?;
        let mut body = response.body;
        assert_eq!(result(body.next_chunk().await)?, Some(vec![0, 255]));
        assert_eq!(result(body.next_chunk().await)?, None);
        Ok(Value::Null)
    });
    let step = task.poll();
    assert_eq!(
        serde_json::to_value(step.ops).ok(),
        Some(json!([{ "id": 0, "kind": "fetch", "payload": {
            "method": "POST", "url": "https://fixture.test/", "headers": [], "hasBody": true
        } }]))
    );
    assert_eq!(task.request_body(0), Some(vec![0, 255]));
    assert_eq!(task.request_body(1), None);
    task.complete_json(0, json!({"status": 200, "headers": [], "body": true}));
    assert_eq!(task.request_body(0), None);
    for (id, bytes) in [(1, Some(vec![0, 255])), (2, None)] {
        assert!(
            matches!(task.poll().ops.as_slice(), [op] if op.id == id && matches!(op.effect, Effect::Read { body: 0 }))
        );
        task.complete_bytes(id, bytes);
    }
    let step = task.poll();
    assert_eq!(step.done, Some(Ok(Value::Null)));
    assert!(matches!(step.ops.as_slice(), [op] if op.id == 0 && matches!(op.effect, Effect::DropBody)));
}

#[test]
fn dropping_local_future_notifies_host_of_pending_effect() {
    let mut task = BridgeTask::new(sync(), |host, signal| async move {
        let mut effect = Box::pin(host.sleep(10, &signal));
        poll_fn(|cx| {
            assert!(effect.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        drop(effect);
        Ok(Value::Null)
    });
    let step = task.poll();
    assert_eq!(step.done, Some(Ok(Value::Null)));
    assert!(matches!(step.ops.as_slice(), [request, abort] if request.id == abort.id
        && matches!(request.effect, Effect::Sleep { .. }) && matches!(abort.effect, Effect::Abort(Value::Null))));
}

#[test]
fn dropping_task_drops_pending_future_and_queue_entries() {
    struct Guard(Rc<Cell<bool>>);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.set(true);
        }
    }
    let dropped = Rc::new(Cell::new(false));
    let guard = Guard(Rc::clone(&dropped));
    let mut task = BridgeTask::new(sync(), |host, signal| async move {
        let _guard = guard;
        result(host.sleep(u64::MAX, &signal).await)?;
        Ok(Value::Null)
    });
    let queue = task.queue.clone();
    assert_eq!(task.poll().ops.len(), 1);
    assert!(!queue.is_empty());
    drop(task);
    assert!(dropped.get());
    assert!(queue.is_empty());
}

#[test]
fn synchronous_effects_return_inline_without_queueing() {
    let mut task = BridgeTask::new(sync(), |host, _| async move {
        assert_eq!(host.now_ms(), 100.0);
        assert_eq!(host.monotonic_ms(), 42.0);
        let mut bytes = [0; 4];
        result(host.random_bytes(&mut bytes))?;
        assert_eq!(bytes, [7; 4]);
        host.log(LogLevel::Info, "test");
        TaskResult::Ok(Value::Null)
    });
    let step = task.poll();
    assert!(step.ops.is_empty());
    assert_eq!(step.done, Some(Ok(Value::Null)));
}

#[test]
fn callback_task_returns_error_descriptor_unchanged() -> serde_json::Result<()> {
    let mut task = call_host("tool".into(), "null", sync())?;
    assert!(matches!(task.poll().ops.as_slice(), [op] if
        matches!(&op.effect, Effect::Call { callback, .. } if callback == "tool")));
    let error = json!({"handle": 8, "name": "ToolError", "message": "failed", "code": "TOOL_FAILED"});
    task.fail(0, error.clone());
    assert_eq!(task.poll().done, Some(Err(error)));
    Ok(())
}

#[test]
fn sse_task_retains_fetch_failure_as_json_cause() -> serde_json::Result<()> {
    let mut task = sse_collect(r#"{"url":"https://fixture.test","method":"GET"}"#, "{}", None, sync())?;
    assert_eq!(task.poll().ops.len(), 1);
    let error = json!({"handle": 12, "name": "TypeError", "message": "fetch failed", "code": "NETWORK"});
    task.fail(0, error.clone());
    assert_eq!(
        task.poll().done,
        Some(Err(json!({
            "code": "TRANSPORT", "message": "fetch failed", "status": null, "cause": error,
        })))
    );
    Ok(())
}

#[test]
fn synchronous_dispatch_copies_random_bytes_and_rejects_a_wrong_length() {
    let sync = SyncEffects::from_dispatch(
        |kind, _| Ok(if kind == "now" { "100" } else { "42" }.into()),
        |len| {
            assert_eq!(len, 2);
            Ok(vec![0, 255])
        },
    );
    let mut task = BridgeTask::new(sync, |host, _| async move {
        let mut bytes = [0; 2];
        result(host.random_bytes(&mut bytes))?;
        assert_eq!(bytes, [0, 255]);
        Ok(Value::Null)
    });
    assert_eq!(task.poll().done, Some(Ok(Value::Null)));

    let sync = SyncEffects::from_dispatch(|_, _| Ok(String::new()), |_| Ok(vec![9]));
    let mut bytes = [1, 2];
    assert_eq!(
        (sync.random)(&mut bytes),
        Err(HostError::Other("unexpected random byte count".into()))
    );
    assert_eq!(bytes, [1, 2]);
}

#[test]
fn deliver_a_finished_grant_before_cancellation_but_interrupt_a_further_wait() {
    use super::{Delivery, ResponseOrder};
    let issued = Delivery::new(ResponseOrder::FinalRead);
    assert!(!issued.batch_reads());
    issued.received(1, || false);
    assert!(issued.interrupt(true));
    issued.received(2, || true);
    assert!(!issued.interrupt(true));
    issued.submitted(1);
    assert!(!issued.polled(true));
    assert!(!issued.interrupt(true));
    issued.submitted(2);
    assert!(issued.polled(true));
    assert!(issued.interrupt(true));
    assert!(!issued.interrupt(false));

    let write = Delivery::new(ResponseOrder::Commit);
    assert!(!write.interrupt(true));

    let normal = Delivery::default();
    assert!(normal.batch_reads());
    normal.received(2, || true);
    assert!(normal.interrupt(true));
    normal.submitted(2);
    assert!(!normal.polled(true));
}
