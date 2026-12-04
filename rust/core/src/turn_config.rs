use crate::accounting::is_safe_integer;

const AUTO: f64 = f64::INFINITY;

fn positive(value: f64) -> bool {
    value >= 1.0 && is_safe_integer(value)
}

fn automatic(value: f64) -> bool {
    value == AUTO || positive(value)
}

/// Return zero for valid options or the first failing field's policy code.
pub fn validate_turn_bound_facts(facts: &[f64], overflow: &str, exhaustion: &str) -> u32 {
    let Ok(
        [
            tokens,
            reserve,
            turn_duration,
            finalize_steps,
            steps,
            calls,
            errors,
            repeat_limit,
            cycle_limit,
            tool_duration,
            error_warning,
            repeat_warning,
            cycle_warning,
            cycle_length,
            parallel,
            result_bytes,
            result_tokens,
            teardown,
        ],
    ) = <[f64; 18]>::try_from(facts)
    else {
        return u32::MAX;
    };
    [
        (1, automatic(tokens)),
        (2, reserve >= 0.0 && is_safe_integer(reserve) && reserve < tokens),
        (3, automatic(turn_duration)),
        (
            4,
            (0.0..=8.0).contains(&finalize_steps) && is_safe_integer(finalize_steps),
        ),
        (5, automatic(steps)),
        (6, automatic(calls)),
        (7, automatic(errors)),
        (8, automatic(repeat_limit)),
        (9, automatic(cycle_limit)),
        (10, automatic(tool_duration)),
        (21, tool_duration == AUTO || tool_duration <= 2_147_483_647.0),
        (11, positive(error_warning)),
        (12, positive(repeat_warning)),
        (13, positive(cycle_warning)),
        (14, positive(cycle_length)),
        (15, positive(parallel)),
        (16, positive(result_bytes)),
        (17, positive(result_tokens)),
        (18, positive(teardown)),
        (19, matches!(overflow, "auto" | "truncate" | "spill")),
        (20, matches!(exhaustion, "force-final-answer" | "stop" | "continue")),
        (22, repeat_limit >= repeat_warning),
        (23, cycle_limit >= cycle_warning),
    ]
    .into_iter()
    .find_map(|(code, valid)| (!valid).then_some(code))
    .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::{AUTO, validate_turn_bound_facts};

    #[test]
    fn turn_bounds_keep_error_precedence() {
        let mut facts = [
            AUTO,
            0.0,
            AUTO,
            0.0,
            AUTO,
            AUTO,
            AUTO,
            AUTO,
            AUTO,
            AUTO,
            4.0,
            3.0,
            2.0,
            4.0,
            8.0,
            4_000_000.0,
            10_000.0,
            30_000.0,
        ];
        assert_eq!(validate_turn_bound_facts(&facts, "auto", "stop"), 0);
        let Some(duration) = facts.get_mut(9) else { return };
        *duration = 2_147_483_648.0;
        let Some(warning) = facts.get_mut(11) else { return };
        *warning = f64::NAN;
        assert_eq!(validate_turn_bound_facts(&facts, "auto", "stop"), 21);
        let Some(errors) = facts.get_mut(6) else { return };
        *errors = f64::NAN;
        assert_eq!(validate_turn_bound_facts(&facts, "auto", "stop"), 7);
        assert_eq!(validate_turn_bound_facts(&[], "auto", "stop"), u32::MAX);
    }
}
