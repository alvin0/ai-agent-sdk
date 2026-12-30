//! Fixed-width validation facts for detached history events.
//!
//! JavaScript observes the original payload, timestamps and extensible message
//! content. This module owns event-field ranges and cross-field admission.

const ABSENT: f64 = f64::NEG_INFINITY;
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

#[derive(Debug, PartialEq, Eq)]
pub struct InvalidEventMetadata;

impl std::fmt::Display for InvalidEventMetadata {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        output.write_str("invalid history metadata phase or length")
    }
}

impl std::error::Error for InvalidEventMetadata {}

/// Returns zero for valid fields or the fixed error ordinal for the phase.
/// An absent optional field is negative infinity; any invalid numeric value
/// that would collide with that sentinel is passed as NaN.
pub fn validate_history_metadata(phase: u32, facts: &[f64]) -> Result<u32, InvalidEventMetadata> {
    let failure = match (phase, facts) {
        (1, [interrupted, usage_shape, usage @ .., omitted_images]) if usage.len() == 6 => {
            validate_assistant(*interrupted, *usage_shape, usage, *omitted_images)
        }
        (2, [duplicate, name_units, arguments]) => validate_tool_call(*duplicate, *name_units, *arguments),
        (3, [source, role, content_count, block_kind, call_id]) => {
            validate_tool_result([*source, *role, *content_count, *block_kind, *call_id])
        }
        (4, [original, seq, before, after]) => validate_history_prune_fields(*original, *seq, *before, *after),
        (5, [before, after, provider, model, usage_shape, usage @ ..]) if usage.len() == 6 => {
            validate_summary([*before, *after, *provider, *model], *usage_shape, usage)
        }
        (6, [threshold, non_compactable, backoff, cooldown]) => {
            validate_history_end_fields(*threshold, *non_compactable, *backoff, *cooldown)
        }
        _ => return Err(InvalidEventMetadata),
    };
    Ok(failure)
}

/// Validate the scalar tool phases. Flags carry the captured boolean facts in argument order.
pub fn validate_history_tool_fields(phase: u32, flags: u32, value: f64) -> Result<u32, InvalidEventMetadata> {
    let flag = |bit: u32| f64::from((flags >> bit) & 1);
    Ok(match phase {
        2 if flags < 4 => validate_tool_call(flag(0), value, flag(1)),
        3 if flags < 16 => validate_tool_result([flag(0), flag(1), value, flag(2), flag(3)]),
        _ => return Err(InvalidEventMetadata),
    })
}

fn validate_assistant(interrupted: f64, shape: f64, usage: &[f64], omitted_images: f64) -> u32 {
    if interrupted != 0.0 && interrupted != 1.0 {
        return 1;
    }
    let usage = validate_usage(shape, usage);
    if usage != 0 {
        return 1 + usage;
    }
    if !optional_integer(omitted_images, 1.0) { 9 } else { 0 }
}

pub(super) fn validate_tool_call(duplicate: f64, name_units: f64, arguments: f64) -> u32 {
    if duplicate != 0.0 {
        1
    } else if !integer_at_least(name_units, 1.0) {
        2
    } else if arguments != 1.0 {
        3
    } else {
        0
    }
}

pub(super) fn validate_tool_result([source, role, content_count, block_kind, call_id]: [f64; 5]) -> u32 {
    if source != 1.0 {
        1
    } else if role != 1.0 || content_count != 1.0 || block_kind != 1.0 || call_id != 1.0 {
        2
    } else {
        0
    }
}

pub fn validate_history_prune_fields(original: f64, seq: f64, before: f64, after: f64) -> u32 {
    if !integer_at_least(original, 1.0) {
        1
    } else if original >= seq {
        2
    } else {
        validate_descending_counts(before, after, 2)
    }
}

fn validate_descending_counts(before: f64, after: f64, offset: u32) -> u32 {
    if !integer_at_least(before, 0.0) {
        offset + 1
    } else if !integer_at_least(after, 0.0) {
        offset + 2
    } else if after > before {
        offset + 3
    } else {
        0
    }
}

fn validate_summary([before, after, provider, model]: [f64; 4], shape: f64, usage: &[f64]) -> u32 {
    let counts = validate_descending_counts(before, after, 0);
    if counts != 0 {
        return counts;
    }
    if !integer_at_least(provider, 1.0) {
        4
    } else if !integer_at_least(model, 1.0) {
        5
    } else {
        let usage = validate_usage(shape, usage);
        if usage != 0 { 5 + usage } else { 0 }
    }
}

pub fn validate_history_end_fields(threshold: f64, non_compactable: f64, backoff: f64, cooldown: f64) -> u32 {
    if !optional_integer(threshold, 1.0) {
        1
    } else if !optional_integer(non_compactable, 0.0) {
        2
    } else if !matches!(backoff, 0.0 | 1.0 | 2.0) {
        3
    } else if !optional_integer(cooldown, 1.0) {
        4
    } else if (backoff == 0.0) != (cooldown == ABSENT) {
        5
    } else if backoff != 0.0 && threshold == ABSENT {
        6
    } else {
        0
    }
}

fn validate_usage(shape: f64, usage: &[f64]) -> u32 {
    if shape == 0.0 {
        return 0;
    }
    if shape != 1.0 {
        return 1;
    }
    for (index, value) in (0..6_u32).zip(usage.iter().copied()) {
        let valid = if index < 2 {
            integer_at_least(value, 0.0)
        } else {
            optional_integer(value, 0.0)
        };
        if !valid {
            return 2 + index;
        }
    }
    0
}

fn optional_integer(value: f64, minimum: f64) -> bool {
    value == ABSENT || integer_at_least(value, minimum)
}

fn integer_at_least(value: f64, minimum: f64) -> bool {
    (minimum..=MAX_SAFE_INTEGER).contains(&value) && value.fract() == 0.0
}

#[cfg(test)]
mod tests {
    use super::{ABSENT, MAX_SAFE_INTEGER, validate_history_metadata, validate_history_tool_fields};

    #[test]
    fn validates_assistant_fields_and_tool_correlation_in_order() {
        let usage = [2.0, 1.0, f64::NAN, 5.0, ABSENT, ABSENT, ABSENT, ABSENT, 0.0];
        assert_eq!(validate_history_metadata(1, &usage), Ok(1));
        let usage = [1.0, 1.0, f64::NAN, 5.0, ABSENT, ABSENT, ABSENT, ABSENT, 0.0];
        assert_eq!(validate_history_metadata(1, &usage), Ok(3));
        assert_eq!(validate_history_metadata(2, &[1.0, 0.0, 0.0]), Ok(1));
        assert_eq!(validate_history_metadata(3, &[0.0, 0.0, 2.0, 0.0, 0.0]), Ok(1));
        assert_eq!(validate_history_metadata(3, &[1.0, 0.0, 1.0, 1.0, 1.0]), Ok(2));
    }

    #[test]
    fn checks_compaction_ranges_before_cross_field_relationships() {
        assert_eq!(validate_history_metadata(4, &[7.0, 7.0, f64::NAN, 0.0]), Ok(2));
        assert_eq!(validate_history_metadata(4, &[7.0, 8.0, MAX_SAFE_INTEGER, 0.0]), Ok(0));
        assert_eq!(validate_history_metadata(4, &[7.0, 8.0, 10.0, 11.0]), Ok(5));
        assert_eq!(validate_history_metadata(6, &[ABSENT, 200.0, 1.0, ABSENT]), Ok(5));
        assert_eq!(validate_history_metadata(6, &[ABSENT, 200.0, 1.0, 1.0]), Ok(6));
        assert_eq!(validate_history_metadata(6, &[700.0, 200.0, 1.0, 1.0]), Ok(0));
    }

    #[test]
    fn scalar_tool_transport_matches_the_array_phases() {
        assert_eq!(
            validate_history_tool_fields(2, 1, 0.0),
            validate_history_metadata(2, &[1.0, 0.0, 0.0])
        );
        assert_eq!(
            validate_history_tool_fields(3, 0b0111, 1.0),
            validate_history_metadata(3, &[1.0, 1.0, 1.0, 1.0, 0.0])
        );
        assert!(validate_history_tool_fields(3, 0b10000, 1.0).is_err());
    }
}
