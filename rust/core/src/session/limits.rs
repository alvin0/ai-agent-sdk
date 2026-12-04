//! Validation order for captured explicit session runtime limits.

use std::fmt;

use crate::accounting::is_safe_integer;

const ABSENT: f64 = f64::NEG_INFINITY;
const AUTO: f64 = f64::INFINITY;
const TIMER_MAX: f64 = 2_147_483_647.0;
const VALID: u32 = 0;
const FIRST_LIST_ERROR: u32 = 6;
const TIMEOUT_ERROR: u32 = 28;
const OVERFLOW_ERROR: u32 = 29;
const EXHAUSTION_ERROR: u32 = 30;
const REPEAT_ERROR: u32 = 31;
const CYCLE_ERROR: u32 = 32;

#[derive(Clone, Copy)]
enum Rule {
    Positive,
    OptIn,
    Timer,
    OptInTimer,
}

// Numeric values start after the five dedicated fields. This table follows
// the public SDK validation order, not input property enumeration order.
const RULES: [Rule; 22] = [
    Rule::Timer,      // teardownTimeoutMs
    Rule::OptInTimer, // modelTimeoutMs
    Rule::Timer,      // modelIdleTimeoutMs
    Rule::Positive,   // maxModelRequestBytes
    Rule::Positive,   // maxModelResponseBytes
    Rule::Positive,   // maxModelStreamEvents
    Rule::Positive,   // maxToolResultBytes
    Rule::OptInTimer, // maxToolDurationMs
    Rule::Timer,      // toolTeardownTimeoutMs
    Rule::Positive,   // maxParallelToolCalls
    Rule::OptIn,      // maxConsecutiveToolErrors
    Rule::Positive,   // consecutiveToolErrorWarningAt
    Rule::Positive,   // repeatToolWarningAt
    Rule::OptIn,      // repeatToolLimit
    Rule::Positive,   // toolCycleWarningAt
    Rule::OptIn,      // toolCycleLimit
    Rule::Positive,   // maxToolCycleLength
    Rule::Positive,   // maxToolResultTokens
    Rule::OptInTimer, // hookTimeoutMs
    Rule::Timer,      // hookTeardownTimeoutMs
    Rule::Timer,      // memoryOperationTimeoutMs
    Rule::Timer,      // observerTimeoutMs
];

const REPEAT_WARNING: usize = 12;
const REPEAT_LIMIT: usize = 13;
const CYCLE_WARNING: usize = 14;
const CYCLE_LIMIT: usize = 15;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidSessionLimitFacts;

impl fmt::Display for InvalidSessionLimitFacts {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid SDK session limit facts")
    }
}

impl std::error::Error for InvalidSessionLimitFacts {}

/// Return the first limit error, in the SDK's validation order. The host
/// distinguishes absent and `'auto'` facts from actual unsupported numbers
/// before crossing the binding, preserving the original property reads.
/// Mode facts are empty when absent, or prefixed with ':' when present.
pub fn session_limit_error(facts: &[f64], overflow: &str, exhausted: &str) -> Result<u32, InvalidSessionLimitFacts> {
    let [tokens, reserve, finalize, duration, user_timeout, ref numeric @ ..] = *facts else {
        return Err(InvalidSessionLimitFacts);
    };
    if numeric.len() != RULES.len() {
        return Err(InvalidSessionLimitFacts);
    }
    let token_error = token_budget_error(tokens, reserve, finalize);
    if token_error != VALID {
        return Ok(token_error);
    }
    if !optional_auto_positive(duration) {
        return Ok(4);
    }
    if user_timeout != ABSENT && !bounded_timer(user_timeout) {
        return Ok(5);
    }
    if let Some(issue) = list_error(numeric) {
        return Ok(issue);
    }
    if !matches!(overflow, "" | ":auto" | ":truncate" | ":spill") {
        return Ok(OVERFLOW_ERROR);
    }
    if !matches!(exhausted, "" | ":force-final-answer" | ":stop" | ":continue") {
        return Ok(EXHAUSTION_ERROR);
    }
    Ok(repetition_error(numeric))
}

fn token_budget_error(tokens: f64, reserve: f64, finalize: f64) -> u32 {
    if !optional_auto_positive(tokens) {
        return 1;
    }
    if reserve != ABSENT && (!is_safe_integer(reserve) || reserve < 0.0 || (tokens.is_finite() && reserve >= tokens)) {
        return 2;
    }
    if finalize != ABSENT && (!is_safe_integer(finalize) || !(0.0..=8.0).contains(&finalize)) {
        return 3;
    }
    VALID
}

fn positive(value: f64) -> bool {
    value >= 1.0 && is_safe_integer(value)
}

fn optional_auto_positive(value: f64) -> bool {
    value == ABSENT || value == AUTO || positive(value)
}

fn bounded_timer(value: f64) -> bool {
    value <= TIMER_MAX && positive(value)
}

fn list_error(numeric: &[f64]) -> Option<u32> {
    for (index, (&value, rule)) in numeric.iter().zip(RULES).enumerate() {
        if value == ABSENT || (value == AUTO && matches!(rule, Rule::OptIn | Rule::OptInTimer)) {
            continue;
        }
        let ordinal = FIRST_LIST_ERROR + u32::try_from(index).ok()?;
        // An explicit 'auto' that is not permitted fails before timeout checks.
        if value == AUTO {
            return Some(ordinal);
        }
        if matches!(rule, Rule::Timer | Rule::OptInTimer) && !bounded_timer(value) {
            return Some(TIMEOUT_ERROR);
        }
        if !positive(value) {
            return Some(ordinal);
        }
    }
    None
}

fn repetition_error(numeric: &[f64]) -> u32 {
    let value = |index| numeric.get(index).copied().unwrap_or(ABSENT);
    let warning = |index, default| {
        let threshold = value(index);
        if threshold == ABSENT { default } else { threshold }
    };
    let repeat_limit = value(REPEAT_LIMIT);
    if repeat_limit.is_finite() && repeat_limit < warning(REPEAT_WARNING, 3.0) {
        return REPEAT_ERROR;
    }
    let cycle_limit = value(CYCLE_LIMIT);
    if cycle_limit.is_finite() && cycle_limit < warning(CYCLE_WARNING, 2.0) {
        return CYCLE_ERROR;
    }
    VALID
}

#[cfg(test)]
mod tests {
    use super::{ABSENT, AUTO, InvalidSessionLimitFacts, session_limit_error};

    #[test]
    fn validates_first_fault_and_distinguishes_wrong_auto_from_timer_overflow() {
        let mut values = [ABSENT; 27];
        assert_eq!(session_limit_error(&values, "", ""), Ok(0));
        values[0] = 3.0;
        values[1] = 3.0;
        values[2] = 9.0;
        values[5] = AUTO;
        values[6] = f64::NAN;
        assert_eq!(session_limit_error(&values, ":no", ":no"), Ok(2));
        values[1] = -0.0;
        assert_eq!(session_limit_error(&values, ":no", ":no"), Ok(3));
        values[2] = ABSENT;
        assert_eq!(session_limit_error(&values, ":no", ":no"), Ok(6));
        values[5] = ABSENT;
        assert_eq!(session_limit_error(&values, ":no", ":no"), Ok(28));
        values[6] = AUTO;
        assert_eq!(session_limit_error(&values, ":no", ":no"), Ok(29));
        assert_eq!(session_limit_error(&values, "", ":no"), Ok(30));
        assert_eq!(session_limit_error(&[], "", ""), Err(InvalidSessionLimitFacts));
    }

    #[test]
    fn applies_repeat_defaults_after_individual_limits() {
        let mut values = [ABSENT; 27];
        values[18] = 2.0;
        values[20] = 1.0;
        assert_eq!(session_limit_error(&values, "", ""), Ok(31));
        values[17] = 2.0;
        assert_eq!(session_limit_error(&values, "", ""), Ok(32));
        values[20] = AUTO;
        assert_eq!(session_limit_error(&values, "", ""), Ok(0));
    }
}
