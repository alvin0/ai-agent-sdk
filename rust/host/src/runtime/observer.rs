//! Each observer has a bounded, independent mailbox. A stalled consumer can
//! lose an event but cannot block a run or prevent another sink receiving it.
use crate::{
    Clock, Error, Moment, Report,
    agent::clock::System,
    core::{
        leaf::identifier::random_draw,
        observation::{CallIds, CallSpans, EmbeddingSummary, RunStatus, RuntimeSpan},
        run_engine::agent::{Packet, Receipts, RunInput},
    },
};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
    mpsc::{Receiver, SyncSender, sync_channel},
};

pub use crate::core::observation::{Correlation, ObservationEvent, ObservationPhase};

/// Receives start and terminal events in publication order on an isolated worker.
/// Delivery is best effort. Return an error to reject an event without stopping the worker.
pub trait Observer: Send + 'static {
    /// Process one privacy-filtered event.
    fn observe(&mut self, event: &ObservationEvent) -> Result<(), Error>;
}

impl<F> Observer for F
where
    F: FnMut(&ObservationEvent) -> Result<(), Error> + Send + 'static,
{
    fn observe(&mut self, event: &ObservationEvent) -> Result<(), Error> {
        self(event)
    }
}

pub(super) struct Observers {
    senders: Vec<SyncSender<Arc<ObservationEvent>>>,
    clock: System,
    calls: bool,
}

impl Observers {
    pub(super) fn start(observers: Vec<Box<dyn Observer>>, calls: bool) -> Result<Option<Arc<Self>>, Error> {
        if observers.is_empty() {
            return Ok(None);
        }
        let mut senders = Vec::with_capacity(observers.len());
        for observer in observers {
            let (sender, receiver) = sync_channel::<Arc<ObservationEvent>>(64);
            std::thread::Builder::new()
                .name("sdk-observer".into())
                .spawn(move || listen(observer, receiver))
                .map_err(|error| Error::host(error.to_string()))?;
            senders.push(sender);
        }
        Ok(Some(Arc::new(Self {
            senders,
            clock: System::default(),
            calls,
        })))
    }
}
pub(super) struct Active {
    observers: Arc<Observers>,
    span: RuntimeSpan,
    terminal_id: String,
    children: Option<Box<(CallSpans, Moment)>>,
}

impl Observers {
    pub(super) fn run(self: &Arc<Self>, input: &RunInput, lost: &AtomicU64) -> Option<Active> {
        let mut active = self.open(RuntimeSpan::run(input), &input.started, lost)?;
        if self.calls {
            let calls = CallSpans::new(&active.span, call_ids);
            active.children = Some(Box::new((calls, input.started.clone())));
        }
        Some(active)
    }

    pub(super) fn embedding(self: &Arc<Self>, lost: &AtomicU64) -> Option<Active> {
        let sample = self.clock.now();
        let ids = [draw::<16>()?, draw::<16>()?, draw::<8>()?];
        self.open(RuntimeSpan::embedding(ids, &sample), &sample, lost)
    }

    fn open(self: &Arc<Self>, span: RuntimeSpan, sample: &Moment, lost: &AtomicU64) -> Option<Active> {
        let event = span.start(draw::<16>()?, sample)?;
        let terminal_id = draw::<16>()?;
        self.publish(event, lost);
        Some(Active {
            observers: self.clone(),
            span,
            terminal_id,
            children: None,
        })
    }

    fn publish(&self, event: ObservationEvent, lost: &AtomicU64) {
        let shared = Arc::new(event);
        for sender in &self.senders {
            if sender.try_send(shared.clone()).is_err() {
                let _ = lost.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| Some(n.saturating_add(1)));
            }
        }
    }
}

fn call_ids() -> Option<CallIds> {
    Some(CallIds {
        span: draw::<8>()?,
        start: draw::<16>()?,
        end: draw::<16>()?,
    })
}

impl Active {
    pub(super) fn dispatch(&mut self, packet: &Packet, lost: &AtomicU64) {
        let Some((calls, sample)) = self.children.as_deref_mut() else {
            return;
        };
        for event in calls.dispatch(packet, sample) {
            self.observers.publish(event, lost);
        }
    }

    pub(super) fn complete(&mut self, receipts: &Receipts, lost: &AtomicU64) {
        let Some((calls, sample)) = self.children.as_deref_mut() else {
            return;
        };
        sample.clone_from(&receipts.at);
        for event in calls.complete(receipts) {
            self.observers.publish(event, lost);
        }
    }

    pub(super) fn run(self, clock: &dyn Clock, outcome: (RunStatus, Option<&Report>), lost: &AtomicU64) {
        let now = clock.now();
        let mut sequence = None;
        if let Some(children) = self.children {
            let (calls, _) = *children;
            let (events, last) = calls.finish(&now);
            for event in events {
                self.observers.publish(event, lost);
            }
            sequence = Some(last);
        }
        if let Some(mut event) = self.span.finish_run(self.terminal_id, &now, outcome) {
            event.sequence = sequence.unwrap_or(event.sequence);
            self.observers.publish(event, lost);
        }
    }

    pub(super) fn embedding(self, outcome: (RunStatus, Option<EmbeddingSummary>), lost: &AtomicU64) {
        let sample = self.observers.clock.now();
        if let Some(event) = self.span.finish_embedding(self.terminal_id, &sample, outcome) {
            self.observers.publish(event, lost);
        }
    }
}

fn listen(mut observer: Box<dyn Observer>, receiver: Receiver<Arc<ObservationEvent>>) {
    for event in receiver {
        let _ = observer.observe(&event);
    }
}
pub(crate) fn draw<const N: usize>() -> Option<String> {
    for attempt in 1..=u32::MAX {
        let mut bytes = [0; N];
        getrandom::fill(&mut bytes).ok()?;
        let data = bytes.into_iter().map(char::from).collect::<String>();
        let id = random_draw(&data, "hex", attempt)?;
        if !id.is_empty() {
            return Some(id);
        }
    }
    None
}
