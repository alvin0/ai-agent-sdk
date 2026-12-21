//! Poll local futures from a host event loop.

use std::{
    future::Future,
    pin::Pin,
    task::{Context, Poll},
};

/// An owned local future. The caller supplies a waker or polls on host promise settlement.
pub struct LocalTask<F> {
    future: Option<Pin<Box<F>>>,
}

impl<F: Future> LocalTask<F> {
    pub fn new(future: F) -> Self {
        Self {
            future: Some(Box::pin(future)),
        }
    }

    /// Returns the result once, then returns `Ready(None)` on subsequent polls.
    pub fn poll(&mut self, cx: &mut Context<'_>) -> Poll<Option<F::Output>> {
        let Some(future) = self.future.as_mut() else {
            return Poll::Ready(None);
        };
        let output = std::task::ready!(future.as_mut().poll(cx));
        self.future = None;
        Poll::Ready(Some(output))
    }
}

/// Runs a future on the calling thread. For synchronous tests; event-loop bindings use
/// `LocalTask` so that host promises can settle between polls.
pub fn block_on<F: Future>(future: F) -> F::Output {
    use std::{
        sync::Arc,
        task::{Wake, Waker},
        thread::{self, Thread},
    };

    struct Unpark(Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, future::poll_fn, rc::Rc, task::Waker};

    #[test]
    fn polls_non_send_future_when_host_settles() {
        let settled = Rc::new(Cell::new(false));
        let mut task = LocalTask::new(poll_fn(|_| {
            if settled.get() {
                Poll::Ready("done")
            } else {
                Poll::Pending
            }
        }));
        let mut context = Context::from_waker(Waker::noop());
        assert_eq!(task.poll(&mut context), Poll::Pending);
        settled.set(true);
        assert_eq!(task.poll(&mut context), Poll::Ready(Some("done")));
        assert_eq!(task.poll(&mut context), Poll::Ready(None));
    }

    #[test]
    fn block_on_handles_wake_during_poll() {
        let ready = Cell::new(false);
        let result = block_on(poll_fn(|cx| {
            if ready.replace(true) {
                Poll::Ready(42)
            } else {
                cx.waker().wake_by_ref();
                Poll::Pending
            }
        }));
        assert_eq!(result, 42);
    }
}
