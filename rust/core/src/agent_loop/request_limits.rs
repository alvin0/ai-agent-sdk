//! Limits on model request retries within one turn.

/// Failed requests a turn may retry before retries start to spend its work steps.
pub const MAX_FREE_REQUEST_RETRIES: u32 = 8;
