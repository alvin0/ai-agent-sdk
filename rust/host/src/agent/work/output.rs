//! Completion of a structured output check.
use super::{Completion, EffectId, Error, Work};

impl Work {
    pub(super) fn validate_output(&mut self, id: EffectId, text: &str) -> Result<(), Error> {
        let validate = self
            .validator
            .as_ref()
            .ok_or_else(|| Error::host("missing output validator"))?;
        self.replies.push(Completion::OutputValidated {
            id,
            valid: validate(text),
        });
        Ok(())
    }
}
