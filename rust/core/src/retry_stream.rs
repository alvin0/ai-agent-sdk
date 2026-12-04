use std::{collections::HashSet, fmt};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidRetryInput;

impl fmt::Display for InvalidRetryInput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid retry stream input")
    }
}

impl std::error::Error for InvalidRetryInput {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadAction {
    Empty = 0,
    RetryError = 1,
    Forward = 2,
    InspectPrefix = 3,
    ReplayPrefix = 4,
}

/// Decide what a precommit read means. A drained stream is retryable until
/// it has buffered reasoning to replay.
pub fn opening(kind: f64, cap_enabled: bool, buffered: bool) -> Result<ReadAction, InvalidRetryInput> {
    match kind {
        0.0 => Ok(if buffered {
            ReadAction::ReplayPrefix
        } else {
            ReadAction::Empty
        }),
        1.0 => Ok(ReadAction::RetryError),
        2.0 => Ok(if cap_enabled {
            ReadAction::InspectPrefix
        } else {
            ReadAction::Forward
        }),
        _ => Err(InvalidRetryInput),
    }
}

/// The host reads each fact when requested, so reflective JS inputs keep
/// their property order, short-circuit behavior and exceptions.
#[derive(Clone, Copy)]
pub enum Fact {
    ReasoningDelta = 0,
    ReasoningStart = 1,
    BlockEnd = 2,
    EndsReasoning = 3,
    BlockId = 4,
}

/// Classify and account for an opt-in reasoning-only prefix. The host owns all
/// chunk objects and interns its block identifiers into comparable IDs.
pub struct ReasoningPrefix {
    reasoning_blocks: HashSet<u32>,
    held: f64,
    cap: f64,
}

impl ReasoningPrefix {
    pub fn new(cap: f64) -> Self {
        Self {
            reasoning_blocks: HashSet::new(),
            held: 0.0,
            cap,
        }
    }

    pub fn hold<E>(&mut self, mut read: impl FnMut(Fact) -> Result<u32, E>) -> Result<bool, E> {
        // Classification happens even at the cap, before committing the prefix.
        Ok(self.reasoning(&mut read)? && self.hold_reasoning())
    }

    pub fn hold_reasoning(&mut self) -> bool {
        let hold = self.held < self.cap;
        if hold {
            self.held += 1.0;
        }
        hold
    }

    fn reasoning<E>(&mut self, read: &mut impl FnMut(Fact) -> Result<u32, E>) -> Result<bool, E> {
        if read(Fact::ReasoningDelta)? != 0 {
            return Ok(true);
        }
        if read(Fact::ReasoningStart)? != 0 {
            self.reasoning_blocks.insert(read(Fact::BlockId)?);
            return Ok(true);
        }
        Ok(read(Fact::BlockEnd)? != 0
            && (read(Fact::EndsReasoning)? != 0 || self.reasoning_blocks.contains(&read(Fact::BlockId)?)))
    }
}

#[cfg(test)]
mod tests {
    use super::{Fact, InvalidRetryInput, ReadAction, ReasoningPrefix, opening};

    #[test]
    fn opens_and_replays_only_the_appropriate_prefix() {
        assert_eq!(opening(0.0, false, false), Ok(ReadAction::Empty));
        assert_eq!(opening(0.0, true, true), Ok(ReadAction::ReplayPrefix));
        assert_eq!(opening(1.0, true, true), Ok(ReadAction::RetryError));
        assert_eq!(opening(2.0, false, false), Ok(ReadAction::Forward));
        assert_eq!(opening(2.0, true, false), Ok(ReadAction::InspectPrefix));
        assert_eq!(opening(f64::NAN, false, false), Err(InvalidRetryInput));
    }

    #[test]
    fn holds_tracked_block_ends_and_still_reads_facts_at_the_cap() {
        let mut prefix = ReasoningPrefix::new(2.0);
        let started = prefix.hold(|fact| match fact {
            Fact::ReasoningDelta => Ok(0),
            Fact::ReasoningStart => Ok(1),
            Fact::BlockId => Ok(11),
            _ => Err("unexpected start fact"),
        });
        assert_eq!(started, Ok(true));
        let ended = prefix.hold(|fact| match fact {
            Fact::BlockEnd => Ok::<_, &str>(1),
            Fact::BlockId => Ok(11),
            _ => Ok(0),
        });
        assert_eq!(ended, Ok(true));
        let at_cap = prefix.hold(|_| Err("error while classifying at cap"));
        assert_eq!(at_cap, Err("error while classifying at cap"));
        assert_eq!(prefix.hold(|_| Ok::<_, &str>(1)), Ok(false));
    }
}
