//! A terminal pull ends ownership except when the registry needs interruption.

/// The work owed by the binding after a model read.
#[derive(Debug, PartialEq, Eq)]
pub enum End {
    /// No active iterator.
    Missing,
    /// The owning call has already closed.
    Detached,
    /// Leave ownership with the registry until interruption.
    Retain,
    /// The adapter failed while reading.
    Fail,
    /// Account for the registry's report.
    Report,
    /// Timestamp a direct completion.
    Time,
}

impl End {
    /// Resolve an iterator receipt without retaining the iterator itself.
    pub fn decide(active: bool, current: bool, registry: bool, failed: bool) -> Self {
        match (active, current, registry, failed) {
            (false, ..) => Self::Missing,
            (_, false, ..) => Self::Detached,
            (_, _, true, true) => Self::Retain,
            (_, _, false, true) => Self::Fail,
            (_, _, true, false) => Self::Report,
            (_, _, false, false) => Self::Time,
        }
    }
}

/// Policy returned by a caller-owned accounting operation.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine) enum AccountingStop {
    Required,
    Unavailable,
}

impl AccountingStop {
    pub(in crate::run_engine) fn select(required: bool, unavailable: bool) -> Option<Self> {
        match (required, unavailable) {
            (true, _) => Some(Self::Required),
            (_, true) => Some(Self::Unavailable),
            _ => None,
        }
    }
}

/// The accounting hook can require a stop even for a successful read.
pub fn accounting(required: bool, unavailable: bool) -> Option<&'static str> {
    AccountingStop::select(required, unavailable).map(|stop| match stop {
        AccountingStop::Required => "required",
        AccountingStop::Unavailable => "unavailable",
    })
}

#[cfg(test)]
mod tests {
    use super::{End, accounting};
    #[test]
    fn registry_errors_keep_ownership_until_interrupted() {
        assert_eq!(End::decide(true, true, true, true), End::Retain);
        assert_eq!(End::decide(true, true, false, true), End::Fail);
        assert_eq!(End::decide(true, false, true, true), End::Detached);
        assert_eq!(accounting(true, true), Some("required"));
    }
}

/// How a session consumes its public events.
#[derive(Clone, Copy)]
pub enum Observation {
    /// Bring a failed listener's report back to the run caller.
    Run,
    /// The pending caller already owns the result.
    Pending,
    /// A team reads the private stream and supplies its own error boundary.
    Team,
}

impl Observation {
    /// Code and description for an observer outside the run boundary.
    pub const FAILURE: &str = "RUN_EVENT_OBSERVER_FAILED";
    /// Safe public message for a failing or timed-out observer.
    pub const MESSAGE: &str = "Runtime event observer did not complete";

    /// Give the observer a deadline and request a terminal report on failure.
    pub fn bounded(self) -> Option<bool> {
        match self {
            Self::Run => Some(true),
            Self::Pending => Some(false),
            Self::Team => None,
        }
    }
}
