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

/// The accounting hook can require a stop even for a successful read.
pub fn accounting(required: bool, unavailable: bool) -> Option<&'static str> {
    match (required, unavailable) {
        (true, _) => Some("required"),
        (_, true) => Some("unavailable"),
        _ => None,
    }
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
