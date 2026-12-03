//! Validation order and numeric rules for provider embedding results.

#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Check {
    Count,
    Index,
    Values,
    Width,
    Truncation,
}

pub const REQUIRE_ARRAY: u8 = 1;
pub const REQUIRE_FINITE: u8 = 2;

/// Hosts apply this order while retaining their original collection and iterator semantics.
#[must_use]
pub fn embedding_vector_policy() -> [u8; 6] {
    [
        Check::Count as u8,
        Check::Index as u8,
        Check::Values as u8,
        Check::Width as u8,
        Check::Truncation as u8,
        REQUIRE_ARRAY | REQUIRE_FINITE,
    ]
}

/// Counts and widths compare exactly. A vector index must be a finite integer;
/// membership and identity are checked against the host collection.
#[must_use]
pub fn embedding_vector_number_matches(value: f64, expected: Option<f64>) -> bool {
    expected.map_or_else(
        || value.is_finite() && value.fract() == 0.0,
        |expected| value == expected,
    )
}

/// Validate a detached Rust numeric vector without narrowing its precision.
#[must_use]
pub fn embedding_vector_is_finite(values: &[f64]) -> bool {
    values.iter().all(|value| value.is_finite())
}

#[cfg(test)]
mod tests {
    use super::{embedding_vector_is_finite, embedding_vector_number_matches, embedding_vector_policy};

    #[test]
    fn uses_stable_precedence_and_exact_double_semantics() {
        assert_eq!(embedding_vector_policy(), [0, 1, 2, 3, 4, 3]);
        assert!(embedding_vector_number_matches(-0.0, None));
        assert!(embedding_vector_number_matches(-0.0, Some(0.0)));
        assert!(embedding_vector_number_matches(-5.0, None));
        assert!(embedding_vector_number_matches(f64::MAX, None));
        assert!(!embedding_vector_number_matches(f64::NAN, Some(f64::NAN)));
        assert!(!embedding_vector_number_matches(1.5, None));
        assert!(!embedding_vector_number_matches(f64::INFINITY, None));
        assert!(embedding_vector_is_finite(&[-0.0, f64::MAX]));
        assert!(!embedding_vector_is_finite(&[0.0, f64::NEG_INFINITY]));
    }
}
