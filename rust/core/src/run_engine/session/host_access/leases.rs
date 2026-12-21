//! Session-only lifetime decisions. These run on the carrier, never in the facade compiler.
#[derive(Clone, Copy)]
struct SessionLease {
    sealed: bool,
    closing: bool,
    active: bool,
}

impl SessionLease {
    fn release(self, reset: bool) -> &'static str {
        match (self.sealed, reset, self.closing, self.active) {
            (true, ..) => "released",
            (false, true, _, true) => "busy",
            (false, false, true, _) => "join",
            (false, false, false, true) => "cancel",
            _ => "finish",
        }
    }
}

fn release([sealed, reset, closing, active]: [bool; 4]) -> &'static str {
    SessionLease {
        sealed,
        closing,
        active,
    }
    .release(reset)
}

/// Reset relinquishes the old session immediately. Close publishes the
/// cleanup promise, including its rejection. Both seal on either outcome.
pub(in crate::run_engine::session) fn cleanup_failure([terminal]: [bool; 1]) -> &'static str {
    if terminal { "report" } else { "propagate" }
}

pub(in crate::run_engine::session) fn observer([available, registered]: [bool; 2]) -> &'static str {
    match (available, registered) {
        (true, false) => "register",
        _ => "reuse",
    }
}

pub(in crate::run_engine::session) fn lifecycle([registered, one_shot, configured]: [bool; 3]) -> &'static str {
    match (registered, one_shot, configured) {
        (true, true, _) => "close",
        (_, _, true) => "keep",
        _ => "unconfigured",
    }
}

pub(super) fn idle([pending, signal, aborted]: [bool; 3]) -> &'static str {
    match (pending, signal, aborted) {
        (false, _, _) => "inactive",
        (true, false, _) => "settle",
        (true, true, true) => "reject",
        (true, true, false) => "subscribe",
    }
}

pub(in crate::run_engine::session) fn session_route([active, observer, stream, callback]: [bool; 4]) -> &'static str {
    match (active || observer, stream, callback) {
        (true, _, _) => "busy",
        (_, true, _) => "stream",
        (_, _, true) => "observe",
        _ => "direct",
    }
}

pub(super) fn memory_lease([exposed, shared]: [bool; 2]) -> &'static str {
    match (exposed, shared) {
        (false, _) => "defer",
        (true, true) => "share",
        (true, false) => "mirror",
    }
}

pub(in crate::run_engine::session) fn storage_lease([configured, registered]: [bool; 2]) -> &'static str {
    match (configured, registered) {
        (true, false) => "bind",
        (true, true) => "reuse",
        _ => "none",
    }
}

pub(super) fn stream_open([port, configured, noop]: [bool; 3]) -> &'static str {
    if port && configured && !noop {
        "synchronous"
    } else {
        "defer"
    }
}

/// Explicitly shared histories are already linked. Exposed private histories
/// need a live mirror. All others stay on the session handle until observed.
pub(super) fn history_attachment([shared, exposed, supplied, retention]: [bool; 4]) -> &'static str {
    match (shared, exposed || supplied || retention) {
        (true, _) => "shared",
        (false, true) => "mirror",
        (false, false) => "defer",
    }
}

pub(super) fn release_plan([cancel, reset, sealed, closing, active]: [bool; 5]) -> &'static str {
    if cancel {
        return if active { "cancel" } else { "released" };
    }
    match release([sealed, reset, closing, active]) {
        "cancel" => "cancelAndClose",
        "finish" if reset => "reset",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closure_precedes_reentry() {
        assert_eq!(release([true, false, true, true]), "released");
        assert_eq!(release([false, true, true, true]), "busy");
        assert_eq!(release([false, false, true, true]), "join");
        assert_eq!(release([false, false, false, true]), "cancel");
    }
}
