//! Admission for an issued wave and ordered publication of tool slots.
use super::lifetimes::{cleanup, settlement};

use super::codes::{SlotFacts, WaveFacts};

/// Ordered handoff, dispatch and interruption instructions.
pub struct Wave {
    /// Deliver the preceding announcement before issuing work.
    pub listen: bool,
    /// Start now but commit only after the listener has advanced.
    pub hold: bool,
    /// Commit the first receipt even after a stop.
    pub commit: bool,
    /// Use a separate signal to finish cleanup.
    pub cleanup: bool,
    /// Wait for the tool body whose callback was interrupted.
    pub linger: bool,
    /// A final hook still receives the aborted batch.
    pub late: bool,
    /// Issue the hook under the clock of this publication.
    pub timed: bool,
}

impl Wave {
    /// Encode the granted work using the shared binding layout.
    pub fn bits(&self) -> u32 {
        use super::codes::WaveGrant;
        (u32::from(self.listen) * WaveGrant::LISTEN)
            | (u32::from(self.hold) * WaveGrant::HOLD)
            | (u32::from(self.commit) * WaveGrant::COMMIT)
            | (u32::from(self.cleanup) * WaveGrant::CLEANUP)
            | (u32::from(self.linger) * WaveGrant::LINGER)
            | (u32::from(self.late) * WaveGrant::LATE)
            | (u32::from(self.timed) * WaveGrant::TIMED)
    }
}

impl From<u32> for Wave {
    fn from(bits: u32) -> Self {
        let f = WaveFacts::from_bits(bits);
        let listen = f.listener && f.heard;
        let late = f.late || (f.aborted && f.heard && f.after_batch);
        Self {
            listen,
            hold: listen && f.hold && f.execute,
            commit: f.commit && f.first,
            cleanup: f.aborted && f.cleaning,
            linger: late && !f.after_batch,
            timed: late || f.timed,
            late,
        }
    }
}

/// The host can publish a synchronous prefix or stop at the next incomplete
/// result. A fatal result waits for earlier receipts to reach the engine.
pub struct SlotGrant {
    /// Await this task without a readiness probe.
    pub wait: bool,
    /// Probe the task without blocking the completed prefix.
    pub probe: bool,
    /// Keep this result for the next publication.
    pub defer: bool,
    /// Recheck the time limit before publishing.
    pub deadline: bool,
    /// Wait for all remaining slots.
    pub ending: bool,
    /// Stop sibling operations.
    pub cancel: bool,
    /// Await pending sibling operations.
    pub drain: bool,
    /// Signal consumer abandonment when releasing an idle batch.
    pub close: bool,
}

impl SlotGrant {
    /// Encode the granted work using the shared binding layout.
    pub fn bits(&self) -> u32 {
        (u32::from(self.wait) * super::codes::SlotGrant::WAIT)
            | (u32::from(self.probe) * super::codes::SlotGrant::PROBE)
            | (u32::from(self.defer) * super::codes::SlotGrant::DEFER)
            | (u32::from(self.deadline) * super::codes::SlotGrant::DEADLINE)
            | (u32::from(self.ending) * super::codes::SlotGrant::ENDING)
            | (u32::from(self.cancel) * super::codes::SlotGrant::CANCEL)
            | (u32::from(self.drain) * super::codes::SlotGrant::DRAIN)
            | (u32::from(self.close) * super::codes::SlotGrant::CLOSE)
    }
}

impl From<u32> for SlotGrant {
    fn from(bits: u32) -> Self {
        let s = SlotFacts::from_bits(bits);
        let required = s.first || s.ending;
        let action = if s.cleanup {
            cleanup([s.pending, s.scoped, s.aborted])
        } else {
            settlement([s.fatal, s.scoped, s.aborted, s.pending])
        };
        Self {
            wait: required && s.promise,
            probe: !required && s.promise,
            defer: !required && s.fatal,
            deadline: !s.fatal,
            ending: s.ending || s.fatal,
            cancel: matches!(action, "cancel" | "cancelAndDrain") || (s.cut && s.scoped && !s.aborted),
            drain: matches!(action, "drain" | "cancelAndDrain"),
            close: action == "close",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{SlotGrant, Wave};

    #[test]
    fn issue_behind_a_listener_and_hold_the_commit() {
        let held = Wave::from(1 + 2 + 4 + 8);
        assert!(held.listen && held.hold);
        let after = Wave::from(2 + 64 + 512);
        assert!(after.late && after.timed && !after.linger);
    }

    #[test]
    fn fatal_slot_follows_a_completed_prefix() {
        let later = SlotGrant::from(256);
        assert!(later.defer && !later.deadline);
        let first = SlotGrant::from(256 + 32 + 2 + 1);
        assert!(!first.defer && first.ending && first.cancel && first.drain);
        assert!(SlotGrant::from(128).probe);
        assert!(SlotGrant::from(128 + 64).wait);
    }
}
