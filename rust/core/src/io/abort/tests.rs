use super::*;
use crate::io::{executor::LocalTask, testing::ScriptedHost};
use std::{
    cell::Cell,
    task::{Context, Waker},
};

#[test]
fn forwards_first_abort_and_notifies_late_subscribers() {
    let parent = AbortController::new();
    let child = AbortController::child(&parent.signal());
    let child_signal = child.signal();
    let received = Rc::new(RefCell::new(None));
    let received_by_listener = Rc::clone(&received);
    let registration = child_signal.on_abort(move |reason| {
        received_by_listener.replace(Some(reason));
    });
    parent.abort("parent");
    child.abort("timer");
    assert!(child_signal.is_aborted());
    assert_eq!(child_signal.reason(), Some(Value::from("parent")));
    assert_eq!(*received.borrow(), child_signal.reason());
    assert!(child_signal.on_abort(|reason| assert_eq!(reason, "parent")).is_none());
    drop(registration);
}

#[test]
fn timeout_can_win_before_parent_abort() {
    let host = ScriptedHost::default();
    let parent = AbortController::new();
    let child = AbortController::child(&parent.signal());
    let mut timer = LocalTask::new(child.timeout_after(&host, 10, "timer"));
    let mut context = Context::from_waker(Waker::noop());
    assert_eq!(timer.poll(&mut context), Poll::Pending);
    host.advance_ms(10);
    assert_eq!(timer.poll(&mut context), Poll::Ready(Some(Ok(()))));
    parent.abort("parent");
    assert_eq!(child.signal().reason(), Some(Value::from("timer")));
}

#[test]
fn dropping_registration_removes_listener() {
    let controller = AbortController::new();
    let called = Rc::new(Cell::new(false));
    let listener = Rc::clone(&called);
    drop(controller.signal().on_abort(move |_| listener.set(true)));
    controller.abort("stop");
    assert!(!called.get());
}

#[test]
fn parent_reason_wins_during_reentrant_callbacks() {
    let parent = AbortController::new();
    let slot = Rc::new(RefCell::new(None::<AbortController>));
    let slot_for_callback = Rc::clone(&slot);
    let _registration = parent.signal().on_abort(move |_| {
        if let Some(child) = slot_for_callback.borrow().as_ref() {
            assert_eq!(child.signal().reason(), Some(Value::from("parent")));
            child.abort("later");
        }
    });
    let child = AbortController::child(&parent.signal());
    slot.replace(Some(child.clone()));
    parent.abort("parent");
    assert_eq!(child.signal().reason(), Some(Value::from("parent")));
}
