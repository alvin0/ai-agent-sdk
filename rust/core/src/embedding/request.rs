//! Model-declared request constraints. The host supplies only the facts each check reaches.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum CapabilityFact {
    WidthDeclared = 0,
    WidthAccepted = 1,
    AllowsTruncation = 2,
    TruncationUnsupported = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum CapabilityDecision {
    Accept = 0,
    MalformedDimension = 1,
    UnsupportedDimension = 2,
    UnsupportedTruncation = 3,
}

/// A declared capability rejects a request only when the relevant fact is present.
/// Width rejection comes before truncation and never reads capabilities for a malformed width.
pub fn request_capabilities<E>(
    width: Option<f64>,
    mut read: impl FnMut(CapabilityFact) -> Result<bool, E>,
) -> Result<CapabilityDecision, E> {
    if let Some(width) = width {
        if !super::usable_limit(width) {
            return Ok(CapabilityDecision::MalformedDimension);
        }
        if read(CapabilityFact::WidthDeclared)? && !read(CapabilityFact::WidthAccepted)? {
            return Ok(CapabilityDecision::UnsupportedDimension);
        }
    }
    if read(CapabilityFact::AllowsTruncation)? && read(CapabilityFact::TruncationUnsupported)? {
        return Ok(CapabilityDecision::UnsupportedTruncation);
    }
    Ok(CapabilityDecision::Accept)
}

/// A fractional declaration can still be used to compare an estimate.
pub fn token_limit_applies(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

/// Relative positions of estimates beyond an inclusive ceiling. Each host supplies a bounded batch.
pub fn oversized_estimates(estimates: &[f64], limit: f64) -> Vec<u32> {
    estimates
        .iter()
        .enumerate()
        .filter(|&(_, &estimate)| estimate > limit)
        .filter_map(|(position, _)| u32::try_from(position).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{CapabilityDecision, CapabilityFact, oversized_estimates, request_capabilities, token_limit_applies};
    use std::convert::Infallible;

    #[test]
    fn reads_declared_facts_in_original_order() -> Result<(), Infallible> {
        let mut seen = Vec::new();
        let decision = request_capabilities::<Infallible>(Some(1.5), |fact| {
            seen.push(fact);
            Ok(true)
        })?;
        assert_eq!(decision, CapabilityDecision::MalformedDimension);
        assert!(seen.is_empty());

        let decision = request_capabilities::<Infallible>(Some(100.0), |fact| {
            seen.push(fact);
            Ok(fact == CapabilityFact::WidthDeclared)
        })?;
        assert_eq!(decision, CapabilityDecision::UnsupportedDimension);
        assert_eq!(seen, [CapabilityFact::WidthDeclared, CapabilityFact::WidthAccepted]);

        let decision = request_capabilities::<Infallible>(None, |_| Ok(true))?;
        assert_eq!(decision, CapabilityDecision::UnsupportedTruncation);
        Ok(())
    }

    #[test]
    fn inclusive_ceiling_preserves_nonfinite_estimator_results() {
        assert!(token_limit_applies(5.5));
        assert!(!token_limit_applies(f64::INFINITY));
        assert!(!token_limit_applies(-0.0));
        assert_eq!(oversized_estimates(&[5.5, 6.0, f64::NAN, f64::INFINITY], 5.5), [1, 3]);
    }
}
