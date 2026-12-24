//! The answers to a program that no longer owns its port.
use super::result::{self, Publication};
use crate::{
    agent_loop::program_constants::{self as codes, CLOSED, RESULT_UNAVAILABLE},
    run_engine::wire::{WireFault, encode},
};

/// Why the port is closed. The host knows whether the program returned.
pub(crate) enum Closed {
    #[cfg(feature = "js-glue")]
    Ended,
    Cancelled,
}

impl Closed {
    pub(crate) const fn refusal(&self) -> (&'static str, &'static str) {
        let message = match self {
            #[cfg(feature = "js-glue")]
            Self::Ended => "the program has ended",
            Self::Cancelled => "the program was cancelled",
        };
        (CLOSED, message)
    }
}

/// The answer to a program that calls a tool before its last call has a reply.
pub(crate) const CALL_IN_FLIGHT: (&str, &str) = (codes::CALL_IN_FLIGHT, "a program may run one tool call at a time");

pub(crate) const NOTHING_RETAINED: (&str, &str) = (RESULT_UNAVAILABLE, "no retained result is available");

/// The run ended before its program did. The host refuses the later calls of
/// a program that returned.
pub(in crate::run_engine) fn cancelled() -> Result<String, WireFault> {
    let (code, message) = Closed::Cancelled.refusal();
    encode(&Publication::Rejected {
        ok: false,
        code,
        message: message.into(),
    })
}

pub(in crate::run_engine) fn nothing_retained() -> Result<String, WireFault> {
    let (code, message) = NOTHING_RETAINED;
    encode(&result::refused(code.into(), message.into()))
}
