use std::collections::HashMap;

/// First committed positions of top-level assistant tool calls in a journal.
/// Projection replacements never retire a historical ID.
#[derive(Debug, Default)]
pub struct AssistantToolIdIndex {
    positions: HashMap<Vec<u16>, f64>,
}

impl AssistantToolIdIndex {
    /// Record a positive, one-based append ordinal. Duplicate insertions
    /// retain the earliest position, using UTF-16 equality for JS identities.
    pub fn record(&mut self, id: &[u16], position: f64) {
        if !position.is_finite() || position <= 0.0 || position.fract() != 0.0 {
            return;
        }
        if let Some(first) = self.positions.get_mut(id) {
            *first = first.min(position);
        } else {
            self.positions.insert(id.to_vec(), position);
        }
    }

    /// Query the committed prefix with an inclusive final append ordinal.
    #[must_use]
    pub fn has_at(&self, id: &[u16], position: f64) -> bool {
        self.positions.get(id).is_some_and(|first| *first <= position)
    }
}

#[cfg(test)]
mod tests {
    use super::AssistantToolIdIndex;

    #[test]
    fn preserves_utf16_ids_and_excludes_appends_after_a_captured_prefix() {
        let mut index = AssistantToolIdIndex::default();
        index.record(&[0xd800], 4.0);
        index.record(&[0xfffd], 5.0);
        index.record(&[0xd800], 7.0);
        assert!(!index.has_at(&[0xd800], 3.9));
        assert!(index.has_at(&[0xd800], 4.0));
        assert!(!index.has_at(&[0xfffd], 4.0));
        assert!(index.has_at(&[0xfffd], 5.0));
        assert!(!index.has_at(&[0xfffd], f64::NAN));
    }
}
