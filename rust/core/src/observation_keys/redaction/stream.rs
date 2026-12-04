use super::{
    BEARER, COLON, EQUALS, bearer_token_unit, consume_word, is_js_whitespace, is_word, named_payload_unit, named_start,
    starts_bearer,
};

// Longest keyword, proxy-authorization, including its optional separator.
const LOOKAHEAD: usize = b"proxy-authorization".len();

#[derive(Clone, Copy)]
enum Phase {
    Seek,
    AfterName,
    BeforeValue,
    Value,
}

/// Recognizes one pass of inline redaction over bounded UTF-16 windows.
/// The host preserves casing and emits untouched source slices.
pub struct ObservationRedactionScanner {
    named: bool,
    phase: Phase,
    previous_word: bool,
    offset: f64,
    edit_start: f64,
}

impl ObservationRedactionScanner {
    #[must_use]
    pub fn new(named: bool) -> Self {
        Self {
            named,
            phase: Phase::Seek,
            previous_word: false,
            offset: 0.0,
            edit_start: 0.0,
        }
    }

    /// Returns the number of consumed units, followed by absolute [start, end) edits.
    /// The host includes the unconsumed lookahead at the start of its next window.
    pub fn scan(&mut self, units: &[u16], final_window: bool) -> Vec<f64> {
        let limit = if final_window {
            units.len()
        } else {
            units.len().saturating_sub(LOOKAHEAD)
        };
        let mut result = vec![0.0];
        let mut position = 0;
        while position < limit {
            let Some(&unit) = units.get(position) else { break };
            if let Phase::Seek = self.phase
                && let Some(end) = self.name_end(units, position, unit)
            {
                self.edit_start = self.offset + unit_count(end);
                self.phase = Phase::AfterName;
                self.previous_word = true;
                position = end;
                continue;
            }
            if self.consume(unit, position, &mut result) {
                self.previous_word = is_word(unit);
                position += 1;
            }
        }
        self.offset += unit_count(position);
        if final_window {
            if let Phase::Value = self.phase {
                result.extend([self.edit_start, self.offset]);
            }
            self.phase = Phase::Seek;
        }
        if let Some(consumed) = result.first_mut() {
            *consumed = unit_count(position);
        }
        result
    }

    fn name_end(&self, units: &[u16], position: usize, unit: u16) -> Option<usize> {
        if self.previous_word {
            return None;
        }
        if self.named {
            named_start(units, position)
        } else if starts_bearer(unit) {
            consume_word(units, position, BEARER)
        } else {
            None
        }
    }

    fn consume(&mut self, unit: u16, position: usize, edits: &mut Vec<f64>) -> bool {
        let payload_unit = if self.named {
            named_payload_unit
        } else {
            bearer_token_unit
        };
        match self.phase {
            Phase::Seek => true,
            Phase::AfterName if self.named && is_js_whitespace(unit) => true,
            Phase::AfterName if self.separator(unit) => {
                self.phase = Phase::BeforeValue;
                true
            }
            Phase::BeforeValue if is_js_whitespace(unit) => true,
            Phase::BeforeValue if payload_unit(unit) => {
                self.phase = Phase::Value;
                true
            }
            Phase::Value if payload_unit(unit) => true,
            // An unconsumed unit may start the next match.
            phase => {
                if let Phase::Value = phase {
                    edits.extend([self.edit_start, self.offset + unit_count(position)]);
                }
                self.phase = Phase::Seek;
                false
            }
        }
    }

    fn separator(&self, unit: u16) -> bool {
        if self.named {
            matches!(unit, COLON | EQUALS)
        } else {
            is_js_whitespace(unit)
        }
    }
}

fn unit_count(units: usize) -> f64 {
    f64::from(u32::try_from(units).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests {
    use super::{LOOKAHEAD, ObservationRedactionScanner};
    use crate::observation_keys::redaction::{BEARER, CREDENTIAL_NAMES};

    #[test]
    fn lookahead_covers_all_keyword_spellings() {
        assert!(BEARER.len() <= LOOKAHEAD);
        assert!(
            CREDENTIAL_NAMES
                .iter()
                .all(|(head, tail)| head.len() + usize::from(!tail.is_empty()) + tail.len() <= LOOKAHEAD)
        );
    }

    #[test]
    fn emits_one_edit_for_a_secret_that_spans_several_windows() {
        let mut scanner = ObservationRedactionScanner::new(true);
        let first: Vec<u16> = " api_key = ".encode_utf16().chain([0xd800; 9_000]).collect();
        let progress = scanner.scan(&first, false);
        assert_eq!(progress, [8_992.0]);
        let final_window = [0xd800; LOOKAHEAD];
        assert_eq!(scanner.scan(&final_window, true), [19.0, 8.0, 9_011.0]);
    }
}
