//! Decisions on a single live host receipt.
pub fn peer_start([attached, pending, draining, remote]: [bool; 4]) -> &'static str {
    match (attached && pending, draining, remote) {
        (false, _, _) => "retired",
        (true, true, _) => "wait",
        (true, false, true) => "transport",
        (true, false, false) => "inject",
    }
}

/// Cancellation must release the close reservation even on failure. Other
/// waits distinguish a failed user wait from an aborted command.
pub fn control_receipt([close, setup, failed, aborted, interrupted, timeout]: [bool; 6]) -> &'static str {
    if close {
        "closed"
    } else if failed && !aborted {
        "failed"
    } else if aborted {
        "cancelled"
    } else if setup {
        "progress"
    } else if interrupted {
        "interrupted"
    } else if timeout {
        "timedOut"
    } else {
        "progress"
    }
}

pub fn control_exit([complete, preserve, aborted]: [bool; 3]) -> &'static str {
    match (complete, preserve, aborted) {
        (true, true, _) | (true, false, false) => "publish",
        (_, _, true) => "abort",
        _ => "continue",
    }
}

pub fn control_error([invalid, team]: [bool; 2]) -> &'static str {
    match (invalid, team) {
        (true, _) => "argument",
        (_, true) => "sdk",
        _ => "error",
    }
}

/// A lead can also have a live external handle. Its own session takes precedence.
#[cfg(feature = "js-glue")]
pub fn member_route([lead, hosted]: [bool; 2]) -> &'static str {
    match (lead, hosted) {
        (true, _) => "lead",
        (_, true) => "hosted",
        _ => "worker",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abort_and_error_precedence() {
        assert_eq!(control_exit([true, true, true]), "publish");
        assert_eq!(control_exit([false, true, true]), "abort");
        for setup in [true, false] {
            for (aborted, cause) in [(true, "cancelled"), (false, "failed")] {
                assert_eq!(control_receipt([true, setup, true, aborted, false, false]), "closed");
                assert_eq!(control_receipt([false, setup, true, aborted, true, true]), cause);
            }
        }
    }
}
