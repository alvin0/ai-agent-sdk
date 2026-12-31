//! A wake can be followed by one more wake, or consume its input in the current run.
/// A peer retains only the latest follow-up while a wake owns it.
pub(super) struct WakeQueue<T> {
    active: Option<T>,
    waiting: Option<T>,
}

impl<T: Copy + Eq> WakeQueue<T> {
    pub(super) fn new() -> Self {
        Self {
            active: None,
            waiting: None,
        }
    }
    pub(super) fn active(&self) -> Option<T> {
        self.active
    }
    pub(super) fn request(&mut self, id: T) -> Option<T> {
        if self.active.is_some() {
            self.waiting = Some(id);
            None
        } else {
            self.active = Some(id);
            Some(id)
        }
    }

    /// A wake covers the deliveries it started with. A direct turn or a running wake
    /// may also cover later deliveries, but only when the journal confirms an answer.
    pub(super) fn after_turn(&mut self, wake: bool, unanswered: bool) -> (bool, bool) {
        if wake {
            self.active = self.waiting.take();
        }
        let covered = self.active.is_some() && !unanswered;
        if covered {
            *self = Self::new();
        }
        (wake || covered, self.active.is_some())
    }

    pub(super) fn finish(&mut self, id: T, absorb: bool) -> Option<T> {
        if self.active != Some(id) {
            return None;
        }
        let waiting = self.waiting.take();
        if absorb {
            return None;
        }
        self.active = waiting;
        self.active
    }
}
