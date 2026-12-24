//! Ownership at the boundary. Receivers retain live references. These
//! transitions only inspect finite facts about the references, so the same
//! Rust functions can be evaluated exhaustively by the facade compiler.

/// Fault triggers cancellation before the next slot. Drain only if a
/// sibling still owns a promise. An already aborted scope is never rearmed.
pub fn settlement([fault, scope, aborted, pending]: [bool; 4]) -> &'static str {
    match (fault && scope && !aborted, pending) {
        (false, _) => "advance",
        (true, true) => "cancelAndDrain",
        (true, false) => "cancel",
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

pub fn tool_wave([settled, review]: [bool; 2]) -> &'static str {
    match (settled, review) {
        (false, true) => "expireReview",
        (false, false) => "expirePolicy",
        (true, true) => "finish",
        (true, false) => "retain",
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
    }
}
