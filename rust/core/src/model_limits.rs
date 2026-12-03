//! Output reservation and model ceiling policy shared by the native and WASM hosts.

/// Default output is capped to the provider ceiling and omitted when it leaves
/// no room for input. Omitted limits are represented by positive infinity.
#[must_use]
pub fn default_output(requested: f64, output_ceiling: f64, context_window: f64) -> f64 {
    if requested.is_nan() || output_ceiling.is_nan() {
        return f64::NAN;
    }
    let capped = if requested == 0.0 && output_ceiling == 0.0 {
        // JavaScript Math.min preserves a negative zero from either argument.
        if requested.is_sign_negative() || output_ceiling.is_sign_negative() {
            -0.0
        } else {
            0.0
        }
    } else {
        requested.min(output_ceiling)
    };
    if capped >= context_window {
        f64::INFINITY
    } else {
        capped
    }
}

/// Technical and provider-output ceilings are inclusive. An output reservation
/// must leave at least one token of the combined window available for input.
#[must_use]
pub fn token_limit_exceeded(requested: f64, limit: f64, reserve_input: bool) -> bool {
    if reserve_input {
        requested >= limit
    } else {
        requested > limit
    }
}

#[cfg(test)]
mod tests {
    use super::{default_output, token_limit_exceeded};

    #[test]
    fn caps_defaults_but_drops_reservations_without_headroom() {
        assert_eq!(default_output(128.0, 64.0, 65.0), 64.0);
        assert_eq!(default_output(128.0, 64.0, 64.0), f64::INFINITY);
        assert_eq!(default_output(16.0, f64::INFINITY, f64::INFINITY), 16.0);
        assert!(default_output(0.0, -0.0, 4.0).is_sign_negative());
        assert!(default_output(-0.0, 0.0, 4.0).is_sign_negative());
    }

    #[test]
    fn reserves_input_without_rejecting_an_exact_output_ceiling() {
        assert!(!token_limit_exceeded(64.0, 64.0, false));
        assert!(token_limit_exceeded(64.0, 64.0, true));
        assert!(token_limit_exceeded(65.0, 64.0, false));
        assert!(!token_limit_exceeded(f64::NAN, 64.0, true));
    }
}
