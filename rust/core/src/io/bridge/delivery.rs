//! Some single-request tasks must consume the last read before honoring
//! cancellation. A host may run application code while releasing a reader.
use std::cell::Cell;

/// Ordering between cancellation and a completed HTTP response.
#[derive(Clone, Copy, Default)]
pub enum ResponseOrder {
    /// Cancellation takes precedence until the caller receives the result.
    #[default]
    Interruptible,
    /// Deliver EOF to the endpoint decoder first. A subsequent poll is cancellable.
    FinalRead,
    /// Complete the issued write independently of a caller waiting for the grant.
    Commit,
}

/// Ordering state for one bridge task. The default does not delay cancellation.
#[derive(Default)]
pub struct Delivery {
    order: ResponseOrder,
    phase: Cell<Phase>,
}

#[derive(Clone, Copy, Default)]
enum Phase {
    #[default]
    Reading,
    Received(u32),
    Submitted,
}

impl Delivery {
    pub(super) fn new(order: ResponseOrder) -> Self {
        Self {
            order,
            ..Self::default()
        }
    }

    /// May the host combine empty reads? When EOF is significant it must
    /// have a distinct ticket, even immediately after an empty chunk.
    pub fn batch_reads(&self) -> bool {
        !matches!(self.order, ResponseOrder::FinalRead)
    }

    /// Record a completed read before the host yields back to its event loop.
    pub fn received(&self, id: u32, eof: impl FnOnce() -> bool) {
        if matches!(self.order, ResponseOrder::FinalRead) && eof() {
            self.phase.set(Phase::Received(id));
        }
    }

    /// The receipt is queued for the next task poll.
    pub fn submitted(&self, id: u32) {
        if matches!(self.phase.get(), Phase::Received(read) if read == id) {
            self.phase.set(Phase::Submitted);
        }
    }

    /// Should the host interrupt the task now?
    pub fn interrupt(&self, cancelled: bool) -> bool {
        cancelled && !matches!(self.order, ResponseOrder::Commit) && matches!(self.phase.get(), Phase::Reading)
    }

    /// For a pending device authorization the next wait still belongs to the caller.
    /// Recheck cancellation immediately if it arrived with the previous response.
    pub fn polled(&self, cancelled: bool) -> bool {
        if matches!(
            (self.order, self.phase.get()),
            (ResponseOrder::FinalRead, Phase::Submitted)
        ) {
            self.phase.set(Phase::Reading);
            return cancelled;
        }
        false
    }
}
