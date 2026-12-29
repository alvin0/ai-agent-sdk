//! Each observer has a bounded, independent mailbox. A stalled consumer can
//! lose whole spans but cannot block a run or prevent another sink receiving it.
use crate::{
    Clock, Error, Moment, Report,
    agent::clock::System,
    core::{
        leaf::identifier::random_draw,
        observation::{RunStatus, run_observations},
    },
};
use std::sync::{
    Arc,
    mpsc::{Receiver, SyncSender, sync_channel},
};

pub use crate::core::observation::{Correlation, ObservationEvent, ObservationPhase};

/// Receives completed spans in start/end order on an isolated worker.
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

type Span = Arc<[ObservationEvent; 2]>;

pub(super) struct Observers {
    senders: Vec<SyncSender<Span>>,
    clock: System,
}

impl Observers {
    pub(super) fn start(observers: Vec<Box<dyn Observer>>) -> Result<Option<Arc<Self>>, Error> {
        if observers.is_empty() {
            return Ok(None);
        }
        let mut senders = Vec::with_capacity(observers.len());
        for observer in observers {
            let (sender, receiver) = sync_channel::<Span>(64);
            std::thread::Builder::new()
                .name("sdk-observer".into())
                .spawn(move || listen(observer, receiver))
                .map_err(|error| Error::host(error.to_string()))?;
            senders.push(sender);
        }
        Ok(Some(Arc::new(Self {
            senders,
            clock: System::default(),
        })))
    }

    pub(super) fn sample(&self) -> Moment {
        self.clock.now()
    }

    pub(super) fn publish(&self, report: &Report, status: RunStatus, start: &Moment) {
        let Some(ids) = identities() else { return };
        if let Some(events) = run_observations(report, status, [start, &self.clock.now()], ids) {
            let span = Arc::new(events);
            for sender in &self.senders {
                let _ = sender.try_send(span.clone());
            }
        }
    }
}

fn listen(mut observer: Box<dyn Observer>, receiver: Receiver<Span>) {
    for span in receiver {
        for event in span.iter() {
            let _ = observer.observe(event);
        }
    }
}

fn identities() -> Option<[String; 3]> {
    Some([draw::<8>()?, draw::<16>()?, draw::<16>()?])
}

fn draw<const N: usize>() -> Option<String> {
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
