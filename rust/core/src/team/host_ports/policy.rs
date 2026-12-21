//! Decisions on a single live host receipt.
pub fn peer_start([attached, pending, draining, remote]: [bool; 4]) -> &'static str {
    match (attached && pending, draining, remote) {
        (false, _, _) => "retired",
        (true, true, _) => "wait",
        (true, false, true) => "transport",
        (true, false, false) => "inject",
    }
}

pub fn spawn([fault, aborted, argument]: [bool; 3]) -> &'static str {
    match (fault, aborted, argument) {
        (false, _, _) => "admit",
        (true, true, _) => "abort",
        (true, _, true) => "invalid",
        (true, _, _) => "failed",
    }
}

pub fn control_entry([aborted, batch]: [bool; 2]) -> &'static str {
    match (aborted, batch) {
        (true, true) => "recordAbort",
        (true, false) => "abort",
        (false, _) => "start",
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

pub fn wait_outcome([interrupted, aborted, threw, own_reason]: [bool; 4]) -> &'static str {
    match (interrupted && !aborted, threw, own_reason) {
        (true, false, _) | (true, true, true) => "interrupted",
        (_, true, _) => "throw",
        _ => "resume",
    }
}

pub fn member_route([lead, hosted]: [bool; 2]) -> &'static str {
    match (lead, hosted) {
        (true, _) => "lead",
        (_, true) => "hosted",
        _ => "worker",
    }
}

/// The wait deadline owns a rejection only if neither the original signal
/// nor a newer worker task superseded that exact deadline.
pub fn deadline_result([expired, cancelled, own]: [bool; 3]) -> &'static str {
    if expired && !cancelled && own {
        "timedOut"
    } else {
        "throw"
    }
}

pub fn control_wait([deadline, pending]: [bool; 2]) -> &'static str {
    if deadline && pending { "deadline" } else { "observe" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abort_and_error_precedence() {
        assert_eq!(control_entry([true, true]), "recordAbort");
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
