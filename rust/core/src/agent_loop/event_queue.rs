//! Capacity-one event handoff. The binding host owns values and promise resolvers.

#[derive(Default)]
pub struct AwaitedEventQueue {
    occupied: bool,
    waiting: bool,
    blocked: bool,
    ended: bool,
    failed: bool,
}

pub(crate) enum Action {
    End,
    Store,
    Deliver,
    WaitForSpace,
    Consume,
    Reject,
    WaitForEvent,
}

impl AwaitedEventQueue {
    pub fn step(&mut self, event: u32) -> u32 {
        match event {
            0 => self.push() as u32,
            1 => self.take() as u32,
            2 | 3 => self.finish(event == 3),
            4 => self.resume_push() as u32,
            _ => 0,
        }
    }

    pub(crate) fn push(&mut self) -> Action {
        if self.ended {
            Action::End
        } else if self.occupied {
            self.blocked = true;
            Action::WaitForSpace
        } else {
            self.publish()
        }
    }

    pub(crate) fn resume_push(&mut self) -> Action {
        if self.ended { Action::End } else { self.publish() }
    }

    fn publish(&mut self) -> Action {
        if std::mem::take(&mut self.waiting) {
            Action::Deliver
        } else {
            self.occupied = true;
            Action::Store
        }
    }

    pub(crate) fn take(&mut self) -> Action {
        if std::mem::take(&mut self.occupied) {
            self.blocked = false;
            Action::Consume
        } else if self.failed {
            Action::Reject
        } else if self.ended {
            Action::End
        } else {
            self.waiting = true;
            Action::WaitForEvent
        }
    }

    pub(crate) fn finish(&mut self, failed: bool) -> u32 {
        self.ended = true;
        self.failed |= failed;
        u32::from(std::mem::take(&mut self.occupied))
            | (u32::from(std::mem::take(&mut self.blocked)) << 1)
            | (u32::from(std::mem::take(&mut self.waiting)) << 2)
    }
}
