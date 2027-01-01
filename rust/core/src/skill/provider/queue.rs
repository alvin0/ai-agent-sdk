//! List calls enter the provider in FIFO order. Dropping an unpolled or
//! queued call must not disturb serialization of any other request.
use futures_util::task::AtomicWaker;
use std::{
    collections::VecDeque,
    future::poll_fn,
    sync::{Arc, Mutex, MutexGuard},
    task::Poll,
};

#[derive(Default)]
pub(super) struct Queue(Mutex<VecDeque<Arc<AtomicWaker>>>);

pub(super) struct Ticket<'a> {
    owner: &'a Queue,
    signal: Arc<AtomicWaker>,
}

impl Queue {
    fn entries(&self) -> MutexGuard<'_, VecDeque<Arc<AtomicWaker>>> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub(super) async fn acquire(&self) -> Ticket<'_> {
        let ticket = Ticket {
            owner: self,
            signal: Arc::new(AtomicWaker::new()),
        };
        self.entries().push_back(ticket.signal.clone());
        poll_fn(|cx| {
            ticket.signal.register(cx.waker());
            if self
                .entries()
                .front()
                .is_some_and(|next| Arc::ptr_eq(next, &ticket.signal))
            {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await;
        ticket
    }
}

impl Drop for Ticket<'_> {
    fn drop(&mut self) {
        let next = {
            let mut entries = self.owner.entries();
            let Some(index) = entries.iter().position(|item| Arc::ptr_eq(item, &self.signal)) else {
                return;
            };
            entries.remove(index);
            if index != 0 {
                return;
            }
            entries.front().cloned()
        };
        if let Some(signal) = next {
            signal.wake()
        }
    }
}
