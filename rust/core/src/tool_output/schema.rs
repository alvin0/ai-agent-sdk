//! Bounded output schema decisions over facts captured by the JavaScript host.
//! No tool value, property key, or string payload is retained by the validator.

const VISIT_LIMIT: u32 = 100_000;

/// The independent support pass precedes traversal of the output value.
/// Each triple describes one node or keyword in the captured schema.
#[must_use]
pub fn supported(facts: &[f64]) -> bool {
    let mut nodes = 0;
    let (triples, remainder) = facts.as_chunks::<3>();
    if !remainder.is_empty() {
        return false;
    }
    triples.iter().all(|triple| match triple {
        [0.0, kind, _] => {
            nodes += 1;
            nodes <= VISIT_LIMIT && matches!(*kind, 1.0 | 2.0)
        }
        [2.0, shape, value] => supported_number(*shape, *value),
        [3.0 | 4.0, count, distinct] => *count > 0.0 && count == distinct,
        [5.0, count, distinct] => *count >= 0.0 && count == distinct,
        _ => false,
    }) && nodes > 0
}

fn supported_number(shape: f64, value: f64) -> bool {
    value.is_finite() && (shape == 0.0 || (shape == 1.0 && value >= 0.0 && value.fract() == 0.0))
}

/// Verdict for the supported subset. An unsupported result takes precedence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Verdict {
    Valid = 0,
    Invalid = 1,
    Unsupported = 2,
}

/// Counts validation visits and reduces scalar evidence incrementally.
#[derive(Debug, Default)]
pub struct OutputSchemaValidator {
    visits: u32,
    invalid: bool,
    unsupported: bool,
}

impl OutputSchemaValidator {
    /// A host stops reading fields immediately when the next visit exceeds this limit.
    #[must_use]
    pub const fn visit_limit() -> u32 {
        VISIT_LIMIT
    }

    /// A triple has an operation and two scalar operands. The host retains
    /// equality semantics for canonical JavaScript JSON and property access.
    pub fn observe(&mut self, facts: &[f64], visits: u32) {
        self.visits = self.visits.saturating_add(visits);
        let (triples, remainder) = facts.as_chunks::<3>();
        if self.visits > VISIT_LIMIT || !remainder.is_empty() {
            self.unsupported = true;
            return;
        }
        for triple in triples {
            match triple {
                [0.0, data, minimum] => self.invalid |= data < minimum,
                [1.0, data, maximum] => self.invalid |= data > maximum,
                [2.0, satisfied, _] => self.invalid |= *satisfied != 1.0,
                _ => self.unsupported = true,
            }
        }
    }

    #[must_use]
    pub fn verdict(&self) -> Verdict {
        if self.unsupported {
            Verdict::Unsupported
        } else if self.invalid {
            Verdict::Invalid
        } else {
            Verdict::Valid
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{OutputSchemaValidator, Verdict, supported};

    #[test]
    fn support_rejects_unsupported_or_duplicate_constraints() {
        assert!(supported(&[0.0, 2.0, 0.0, 2.0, 1.0, 3.0, 4.0, 2.0, 2.0]));
        assert!(!supported(&[0.0, 2.0, 0.0, 0.0, 0.0, 0.0]));
        assert!(!supported(&[0.0, 2.0, 0.0, 2.0, 1.0, 3.5]));
        assert!(!supported(&[0.0, 2.0, 0.0, 4.0, 2.0, 1.0]));
    }

    #[test]
    fn an_invalid_branch_does_not_mask_the_visit_limit() {
        let mut validator = OutputSchemaValidator::default();
        validator.observe(&[0.0, 1.0, 5.0], 50_000);
        assert_eq!(validator.verdict(), Verdict::Invalid);
        validator.observe(&[1.0, 4.0, 5.0], 50_000);
        assert_eq!(validator.verdict(), Verdict::Invalid);
        validator.observe(&[], 1);
        assert_eq!(validator.verdict(), Verdict::Unsupported);
    }

    #[test]
    fn bounds_follow_javascript_comparison_on_numbers_and_measured_counts() {
        let mut validator = OutputSchemaValidator::default();
        validator.observe(&[0.0, f64::NAN, 5.0, 1.0, -0.0, 0.0, 1.0, 2.0, 2.0], 3);
        assert_eq!(validator.verdict(), Verdict::Valid);
        validator.observe(&[2.0, 0.0, 0.0], 1);
        assert_eq!(validator.verdict(), Verdict::Invalid);
    }
}
