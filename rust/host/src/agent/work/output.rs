//! Completion of a structured output check.
use super::{EffectId, Error, Work};

impl Work {
    pub(super) fn validate_output(&mut self, id: EffectId, text: &str) -> Result<(), Error> {
        let validate = self
            .validator
            .as_mut()
            .ok_or_else(|| Error::host("missing output validator"))?;
        self.replies.push(validate.check(id, text));
        Ok(())
    }
}
