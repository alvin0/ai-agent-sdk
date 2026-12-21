//! Ownership at the boundary. Receivers retain live references. These
//! transitions only inspect finite facts about the references, so the same
//! Rust functions can be evaluated exhaustively by the facade compiler.

pub fn start_tool([same_slot, started, rejected, program, host]: [bool; 5]) -> &'static str {
    match (same_slot && !started, rejected, program, host) {
        (false, ..) => "invalid",
        (_, true, _, _) => "rejected",
        (_, _, false, _) => "launch",
        (_, _, true, false) => "missing",
        (_, _, true, true) => "attach",
    }
}

pub fn retention([lifecycle, review, retained]: [bool; 3]) -> &'static str {
    if lifecycle {
        "measure"
    } else if review || retained {
        "retain"
    } else {
        "release"
    }
}

/// Fault triggers cancellation before the next slot. Drain only if a
/// sibling still owns a promise. An already aborted scope is never rearmed.
pub fn settlement([fault, scope, aborted, pending]: [bool; 4]) -> &'static str {
    match (fault && scope && !aborted, pending) {
        (false, _) => "advance",
        (true, true) => "cancelAndDrain",
        (true, false) => "cancel",
    }
}

pub fn catalog_receipt([context, pair, facts, renderer]: [bool; 4]) -> &'static str {
    match (context, pair, facts, renderer) {
        (true, _, true, true) => "render",
        (true, true, true, false) => "pair",
        (true, false, true, false) => "empty",
        _ => "model",
    }
}

pub fn cleanup([pending, scoped, aborted]: [bool; 3]) -> &'static str {
    match (pending, scoped && (pending || !aborted)) {
        (true, true) => "cancelAndDrain",
        (true, false) => "drain",
        (false, true) => "close",
        (false, false) => "dispose",
    }
}

pub fn restore_lease([existing, sealed, busy]: [bool; 3]) -> &'static str {
    match (existing, sealed, busy) {
        (true, false, _) => "reuse",
        (false, _, false) => "create",
        _ => "deny",
    }
}

pub fn tool_wave([settled, review]: [bool; 2]) -> &'static str {
    match (settled, review) {
        (false, true) => "expireReview",
        (false, false) => "expirePolicy",
        (true, true) => "finish",
        (true, false) => "retain",
    }
}

pub fn effect_signal([commit, has_first, cancelled, cleanup]: [bool; 4]) -> &'static str {
    if commit && has_first {
        "commit"
    } else if cancelled && cleanup {
        "shield"
    } else {
        "inherit"
    }
}

pub fn hook_reply([aborted, failed, teardown]: [bool; 3]) -> &'static str {
    if aborted && !(failed && teardown) {
        "discard"
    } else {
        "deliver"
    }
}

pub fn dispatch_abort([entered, cancelled, opened, single, before]: [bool; 5]) -> &'static str {
    if entered && cancelled && !opened && single && before {
        "mark"
    } else {
        "skip"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_faults_do_not_cancel_again() {
        assert_eq!(settlement([true, true, false, true]), "cancelAndDrain");
        assert_eq!(settlement([true, true, true, true]), "advance");
        assert_eq!(cleanup([true, true, true]), "cancelAndDrain");
        assert_eq!(start_tool([true, true, true, true, false]), "invalid");
    }
}
