//! A model pull can finish before its last iterator read. Route exactly one
//! reply to a subsequent pull, or retain it for teardown after interruption.
#[cfg_attr(feature = "js-glue", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Default)]
enum Read {
    #[default]
    Idle,
    Pending,
    Buffered,
    Failed,
}

/// Receipts from an iterator, the consumer and the pull timer.
pub enum Receipt<'a> {
    /// A consumer requested the next window.
    Pull,
    /// The iterator resolved.
    Value,
    /// The iterator rejected.
    Failure,
    /// The consumer closed the stream.
    Interrupt,
    /// The current read window stopped growing.
    Progress,
    /// The pull deadline expired.
    Timeout,
    /// End of input or terminal read failure.
    End,
    /// A delegated window filled.
    Full,
    /// A window filled while recording the first output.
    Filled,
    /// The chunk observer threw.
    Refused,
    /// The first observed chunk of this kind.
    Chunk(&'a str),
    /// The host already recorded first output.
    Timed,
}

/// A single synchronous instruction to the cursor owner.
#[derive(Debug, PartialEq)]
pub enum Grant {
    /// No work remains for this receipt.
    Ignore,
    /// Issue the next iterator read.
    Read,
    /// Reuse the outstanding read.
    Wait,
    /// Take the buffered item.
    Consume,
    /// Take the buffered rejection.
    ConsumeFailure,
    /// Return the previous interruption.
    Closed,
    /// Retain this item until the next pull.
    Buffer,
    /// Return the late value at teardown.
    Late,
    /// Return the late rejection at teardown.
    LateFailure,
    /// Append to the current pull.
    Accept,
    /// Reject the current pull.
    Fail,
    /// Interrupt the reader.
    Close,
    /// Interrupt with one buffered value.
    CloseBuffered,
    /// Interrupt with one buffered rejection.
    CloseFailed,
    /// Return a partial batch.
    Flush,
    /// Time and return the pending batch.
    Wake,
    /// Finish the stream.
    End,
    /// Allow the binding to read subsequent full windows.
    Delegate,
    /// Propagate an observer exception.
    Refuse,
    /// Record the first output time.
    Stamp,
    /// Notify the chunk observer.
    Deliver,
    /// Acknowledge the time already supplied.
    Timed,
}

/// Read fence and permission to fulfill subsequent pulls locally.
#[cfg_attr(feature = "js-glue", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Default)]
pub struct Cursor {
    read: Read,
    closed: bool,
    attached: bool,
    noted: bool,
}

impl Cursor {
    /// Attached cursors report the first output to the model call.
    pub fn new(attached: bool) -> Self {
        Self {
            attached,
            noted: !attached,
            ..Self::default()
        }
    }

    /// A timed or observed stream can consume the rest of the read window locally.
    pub fn direct(&self) -> bool {
        self.noted
    }

    /// Resolve one receipt. A timer for an already completed pull cannot settle its replacement.
    pub fn receive(&mut self, event: Receipt<'_>, current: bool) -> Grant {
        use Receipt::{Chunk, End, Failure, Full, Interrupt, Progress, Pull, Refused, Timed, Timeout, Value};
        match event {
            Chunk(kind) => self.note(kind),
            Timed => {
                self.noted = true;
                Grant::Timed
            }
            Pull if self.closed => Grant::Closed,
            Failure if self.closed => Grant::LateFailure,
            Value if self.closed => Grant::Late,
            _ if self.closed => Grant::Ignore,
            Pull => self.pull(),
            Interrupt => self.close(),
            Value | Failure => self.arrive(current, matches!(event, Failure)),
            Progress if current => Grant::Flush,
            Timeout if current => Grant::Wake,
            Progress | Timeout => Grant::Ignore,
            Full if self.attached && self.noted => Grant::Delegate,
            Full | Receipt::Filled => self.complete(Grant::Flush),
            End => self.complete(Grant::End),
            Refused => self.complete(Grant::Refuse),
        }
    }

    fn complete(&mut self, action: Grant) -> Grant {
        self.read = Read::Idle;
        action
    }

    fn pull(&mut self) -> Grant {
        match std::mem::replace(&mut self.read, Read::Pending) {
            Read::Idle => Grant::Read,
            Read::Pending => Grant::Wait,
            Read::Buffered => Grant::Consume,
            Read::Failed => Grant::ConsumeFailure,
        }
    }

    fn close(&mut self) -> Grant {
        self.closed = true;
        match self.read {
            Read::Buffered => Grant::CloseBuffered,
            Read::Failed => Grant::CloseFailed,
            Read::Idle | Read::Pending => Grant::Close,
        }
    }

    fn arrive(&mut self, current: bool, failed: bool) -> Grant {
        if current {
            return if failed { Grant::Fail } else { Grant::Accept };
        }
        self.read = if failed { Read::Failed } else { Read::Buffered };
        Grant::Buffer
    }

    fn note(&mut self, kind: &str) -> Grant {
        if !self.attached {
            return Grant::Deliver;
        }
        if !self.noted && crate::runtime::policy::call_output(kind) {
            self.noted = true;
            return Grant::Stamp;
        }
        Grant::Ignore
    }
}

#[cfg(test)]
mod tests {
    use super::{Cursor, Grant, Receipt};

    #[test]
    fn pending_read_outlives_a_partial_pull() {
        let mut state = Cursor::new(true);
        assert_eq!(state.receive(Receipt::Pull, false), Grant::Read);
        assert_eq!(state.receive(Receipt::Timeout, true), Grant::Wake);
        assert_eq!(state.receive(Receipt::Pull, false), Grant::Wait);
        assert_eq!(state.receive(Receipt::Progress, true), Grant::Flush);
        assert_eq!(state.receive(Receipt::Value, false), Grant::Buffer);
        assert_eq!(state.receive(Receipt::Chunk("block-start"), false), Grant::Ignore);
        assert_eq!(state.receive(Receipt::Chunk("text-delta"), false), Grant::Stamp);
        assert_eq!(state.receive(Receipt::Pull, false), Grant::Consume);
        assert_eq!(state.receive(Receipt::Full, true), Grant::Delegate);
        assert_eq!(state.receive(Receipt::Timeout, true), Grant::Wake);
        assert_eq!(state.receive(Receipt::Failure, false), Grant::Buffer);
        assert_eq!(state.receive(Receipt::Interrupt, false), Grant::CloseFailed);
        assert_eq!(state.receive(Receipt::Pull, false), Grant::Closed);
    }
}
