//! Diagnostic context and extractive evidence verified over line metadata.

const EVIDENCE: u8 = 1;
const FIRST_FAILURE: u8 = 2;

/// Each byte represents one source line. A diagnostic keeps one preceding and
/// two following lines. The first critical failure keeps the whole tail.
#[must_use]
pub fn diagnostic_lines(classification: &[u8]) -> Vec<u32> {
    let Ok(length) = u32::try_from(classification.len()) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    let mut covered = 0;
    for (index, &facts) in (0..length).zip(classification) {
        let diagnostic = facts & EVIDENCE != 0;
        if facts & FIRST_FAILURE != 0 {
            let start = if diagnostic { index.saturating_sub(1) } else { index };
            append_range(&mut result, &mut covered, start, length);
            break;
        }
        if diagnostic {
            let end = index.saturating_add(3).min(length);
            append_range(&mut result, &mut covered, index.saturating_sub(1), end);
        }
    }
    result
}

fn append_range(result: &mut Vec<u32>, covered: &mut u32, start: u32, end: u32) {
    result.extend((start.max(*covered)..end).map(|index| index + 1));
    *covered = (*covered).max(end);
}

/// A verifier's increasing list of claimed one-based source line numbers.
/// The host compares the original text after every accepted numeric claim.
#[derive(Debug)]
pub struct EvidenceSelection {
    line_count: u32,
    selected: Vec<u32>,
}

impl EvidenceSelection {
    #[must_use]
    pub fn new(line_count: u32) -> Self {
        Self {
            line_count,
            selected: Vec::new(),
        }
    }

    /// Validate the numeric claim before the host accesses the selected line.
    /// A host discards the entire selection when any text comparison fails.
    pub fn accept_line(&mut self, line: f64) -> bool {
        let previous = self.selected.last().copied().unwrap_or_default();
        if !(1.0..=f64::from(self.line_count)).contains(&line) || line <= f64::from(previous) || line.fract() != 0.0 {
            return false;
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "line is validated as a positive integral value within the u32 source length"
        )]
        let line = line as u32;
        self.selected.push(line);
        true
    }

    #[must_use]
    pub fn covers(&self, required: &[u32]) -> bool {
        !required.is_empty() && required.iter().all(|line| self.selected.binary_search(line).is_ok())
    }

    #[must_use]
    pub fn selected(&self) -> &[u32] {
        &self.selected
    }
}

#[cfg(test)]
mod tests {
    use super::{EvidenceSelection, diagnostic_lines};

    #[test]
    fn merges_context_and_full_failure_tail_without_filling_unrelated_gaps() {
        assert_eq!(diagnostic_lines(&[0, 1, 0, 0, 0, 0, 2, 0, 0]), [1, 2, 3, 4, 7, 8, 9]);
        assert_eq!(diagnostic_lines(&[0, 0, 3, 0]), [2, 3, 4]);
        assert_eq!(diagnostic_lines(&[1, 1, 1]), [1, 2, 3]);
        assert!(diagnostic_lines(&[0, 0]).is_empty());
    }

    #[test]
    fn rejects_non_integer_duplicate_and_out_of_range_claims() {
        let mut state = EvidenceSelection::new(5);
        for line in [0.0, -0.0, 1.5, f64::NAN, f64::INFINITY, 6.0] {
            assert!(!state.accept_line(line));
        }
        assert!(state.accept_line(2.0));
        assert!(!state.accept_line(2.0));
        assert!(!state.accept_line(1.0));
        assert!(state.accept_line(5.0));
        assert_eq!(state.selected(), [2, 5]);
        assert!(state.covers(&[5, 2, 2]));
        assert!(!state.covers(&[]));
        assert!(!state.covers(&[2, 3]));
    }
}
