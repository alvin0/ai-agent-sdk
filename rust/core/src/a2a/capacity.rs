//! Retained conversation limits and session lease decisions.
use super::{peer::A2aError, policy};
use serde_json::json;

pub(crate) enum Capacity {
    Sessions,
    Tasks,
}
impl Capacity {
    #[cfg(feature = "js-glue")]
    pub(crate) const fn field(&self) -> &'static str {
        match self {
            Self::Sessions => "maxSessions",
            Self::Tasks => "maxTasksPerSession",
        }
    }
    pub(super) fn admit(self, count: usize, max: u32) -> Result<(), A2aError> {
        if policy::at_capacity(&json!(count), &json!(max)) {
            return Err(A2aError(self.message(&max.to_string())));
        }
        Ok(())
    }
    pub(crate) fn message(&self, count: &str) -> String {
        match self {
            Self::Sessions => format!("A2A executor reached its {count}-session limit"),
            Self::Tasks => format!("A2A session reached its {count}-task limit"),
        }
    }
}

/// Decide retention after session use. Busy conversations never expire.
pub fn retain_session(busy: bool, elapsed: std::time::Duration, ttl: u32) -> bool {
    !expired(busy, elapsed, std::time::Duration::from_millis(ttl.into()))
}

pub(super) fn expired<T: PartialOrd>(busy: bool, elapsed: T, ttl: T) -> bool {
    !busy && elapsed >= ttl
}
/// Unauthenticated sessions use a shared anonymous owner within each tenant.
pub const ANONYMOUS: &str = "anonymous";

/// The host reports pending promises separately from successfully acquired leases.
#[cfg(feature = "js-glue")]
pub(crate) enum SessionUse {
    Acquire,
    Release,
    Rejected,
}
#[cfg(feature = "js-glue")]
impl SessionUse {
    pub(crate) fn change(self, active: f64) -> (f64, bool) {
        match self {
            Self::Acquire => (active + 1.0, false),
            Self::Release => (active - 1.0, active < 1.0),
            Self::Rejected => (active - 1.0, active == 1.0),
        }
    }
}
