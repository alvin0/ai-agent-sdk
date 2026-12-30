//! Request ceilings. Hosts defer property reads until the preceding constraint passes.
use super::token_limit_exceeded;

/// The technical context ceiling applies before resolving an output reservation.
#[derive(Clone, Copy)]
pub enum Ceiling {
    /// Hard maximum context size.
    Context,
    /// Hard maximum output size.
    Output,
    /// Effective combined window with one token reserved for input.
    Headroom,
}

impl Ceiling {
    /// Test a caller's request against a declared limit.
    pub fn exceeded(self, requested: f64, limit: f64) -> bool {
        token_limit_exceeded(requested, limit, matches!(self, Self::Headroom))
    }

    /// Check an explicit or inherited output request in provider order.
    pub fn output<E>(mut exceeds: impl FnMut(Self) -> Result<bool, E>) -> Result<Option<Self>, E> {
        if exceeds(Self::Output)? {
            Ok(Some(Self::Output))
        } else if exceeds(Self::Headroom)? {
            Ok(Some(Self::Headroom))
        } else {
            Ok(None)
        }
    }

    /// Error code for a rejected reservation.
    pub fn code(self) -> &'static str {
        match self {
            Self::Context => "INVALID_MODEL_INFO",
            Self::Output | Self::Headroom => "OUTPUT_TOKEN_LIMIT_EXCEEDED",
        }
    }

    /// Details following the model label. Leave number formatting to the caller.
    pub fn detail<T>(self, requested: T, limit: T, text: impl Fn(&'static str) -> T) -> [T; 5] {
        match self {
            Self::Context => [
                text(" was asked for a "),
                requested,
                text("-token context window, above its "),
                limit,
                text("-token technical ceiling"),
            ],
            Self::Output => [
                text(" supports at most "),
                limit,
                text(" output tokens, received "),
                requested,
                text(""),
            ],
            Self::Headroom => [
                text(" cannot reserve "),
                requested,
                text(" output tokens inside its "),
                limit,
                text("-token combined context window"),
            ],
        }
    }
}
