//! Replacement checks in the observable order of the history API.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Violation {
    Span,
    Targets,
    Outside,
    NoMessage,
    Invisible,
}

impl Violation {
    pub(crate) const fn message(self) -> &'static str {
        match self {
            Self::Span => "history replace span must reference an earlier inclusive sequence range",
            Self::Targets => "history replace targets must be unique earlier sequence numbers",
            Self::Outside => "history replace targets must stay within its inclusive sequence range",
            Self::NoMessage => "history replacement entry must carry a message",
            Self::Invisible => "history replace targets must reference current visible messages",
        }
    }
}

/// Evaluate the bounds in order. A binding may supply fallible, observable endpoints.
pub(crate) fn span<E>(
    next: f64,
    from: impl Fn() -> Result<f64, E>,
    to: impl Fn() -> Result<f64, E>,
) -> Result<bool, E> {
    let invalid = from()?.fract() != 0.0 || to()?.fract() != 0.0 || from()? < 1.0 || to()? < from()? || to()? >= next;
    Ok(!invalid)
}

pub(crate) fn contains<E>(
    seq: f64,
    from: impl FnOnce() -> Result<f64, E>,
    to: impl FnOnce() -> Result<f64, E>,
) -> Result<bool, E> {
    let outside = seq < from()? || seq > to()?;
    Ok(!outside)
}

pub(crate) fn target(value: f64, next: f64) -> bool {
    let invalid = value.fract() != 0.0 || value < 1.0 || value >= next;
    !invalid
}

pub(crate) fn carries_message(yes: bool) -> Result<(), Violation> {
    yes.then_some(()).ok_or(Violation::NoMessage)
}

#[cfg(feature = "js-glue")]
pub(crate) fn present(yes: bool) -> Result<(), Violation> {
    yes.then_some(()).ok_or(Violation::Invisible)
}
