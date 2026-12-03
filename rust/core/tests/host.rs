use ai_agent_sdk_core::{
    execution::{TurnAction as Action, TurnFeedback as Feedback},
    host::{RunError, TurnExit, run_turn},
};
use std::{
    cell::Cell,
    future::{Future, pending},
    pin::pin,
    task::{Context, Poll, Waker},
};

#[test]
fn orderly_completion_awaits_each_host_action() {
    let mut calls = Vec::new();
    let result = {
        let mut turn = pin!(run_turn(async |action| {
            calls.push(action);
            let feedback = match action {
                Action::RequestWorkRound => Feedback::Dispatch,
                Action::EnsureTerminalAnswer => Feedback::Continue,
                _ => Feedback::Stop,
            };
            Ok::<_, ()>(feedback)
        }));
        turn.as_mut().poll(&mut Context::from_waker(Waker::noop()))
    };
    assert!(matches!(result, Poll::Ready(Ok(TurnExit::Finished))));
    assert_eq!(
        calls,
        [
            Action::RequestWorkRound,
            Action::DispatchTools,
            Action::OpenFinalizeWindow,
            Action::BeforeCompletion,
            Action::EnsureTerminalAnswer,
            Action::AfterTurn,
            Action::RecheckTerminalAnswer,
        ]
    );
}

#[test]
fn host_failure_retains_the_application_error() {
    let mut turn = pin!(run_turn(async |_| Err("provider disconnected")));
    assert!(matches!(
        turn.as_mut().poll(&mut Context::from_waker(Waker::noop())),
        Poll::Ready(Err(RunError::Host("provider disconnected")))
    ));
}

#[test]
fn cancellation_drops_in_flight_host_work() {
    struct Lease<'a>(&'a Cell<bool>);
    impl Drop for Lease<'_> {
        fn drop(&mut self) {
            self.0.set(true);
        }
    }

    let released = Cell::new(false);
    {
        let mut turn = pin!(run_turn(async |_| {
            let _lease = Lease(&released);
            pending::<Result<Feedback, ()>>().await
        }));
        assert!(turn.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_pending());
        assert!(!released.get());
    }
    assert!(released.get());
}
