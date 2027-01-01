//! The answers to a program that no longer owns its port.
use super::result::{self, Publication};
use crate::{
    agent_loop::program_constants::{self as codes, CLOSED, RESULT_UNAVAILABLE},
    run_engine::wire::{WireFault, decode, encode},
};

/// Why the port is closed. The host knows whether the program returned.
#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Closed {
    Ended,
    Cancelled,
}

impl Closed {
    /// A port that has ended refuses further calls even before an outstanding reply settles.
    pub(crate) fn call_refusal(ended: Option<Self>, pending: bool) -> Option<(&'static str, &'static str)> {
        match ended {
            Some(stop) => Some(stop.refusal()),
            None => pending.then_some(CALL_IN_FLIGHT),
        }
    }

    /// A returned program takes precedence over later cancellation of its signal.
    #[cfg(feature = "js-glue")]
    pub(crate) const fn observed(ended: Option<bool>, aborted: bool) -> Option<Self> {
        match ended {
            Some(true) => Some(Self::Ended),
            Some(false) => Some(Self::Cancelled),
            None if aborted => Some(Self::Cancelled),
            None => None,
        }
    }

    #[cfg(feature = "js-glue")]
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Ended => "ended",
            Self::Cancelled => "cancelled",
        }
    }

    pub(crate) const fn refusal(&self) -> (&'static str, &'static str) {
        let message = match self {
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
    refused(Closed::Cancelled)
}

/// The answer to a child that ends after its run did.
pub(super) fn left(reply: &super::work::Reply) -> Result<String, WireFault> {
    refused(reply.closed.unwrap_or(Closed::Cancelled))
}

pub(in crate::run_engine) fn gone(packet: &str) -> Result<String, WireFault> {
    left(&decode(packet)?)
}

fn refused(closed: Closed) -> Result<String, WireFault> {
    let (code, message) = closed.refusal();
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
