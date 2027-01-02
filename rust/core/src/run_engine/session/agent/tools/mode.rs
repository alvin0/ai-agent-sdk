//! Concurrency declarations are advisory. A failed classifier is always exclusive.
use super::{Classifier, DeserializeOwned, Error, Mode, ToolMode, Value, invalid_arguments};

pub(super) fn classify(check: &Classifier, args: &Value) -> ToolMode {
    let safe = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(args))).ok();
    crate::run_engine::execution::execution_mode_of(safe)
}

impl Mode<'_> {
    pub(super) fn prepare<A: DeserializeOwned>(self, args: Value) -> Result<(A, ToolMode), Error> {
        let Some(check) = self.classify else {
            let parsed = serde_json::from_value(args).map_err(invalid_arguments)?;
            let mode = if self.rewrites.is_some_and(|check| check()) {
                ToolMode::Exclusive
            } else {
                self.declared
            };
            return Ok((parsed, mode));
        };
        let parsed = A::deserialize(&args).map_err(invalid_arguments)?;
        if self.rewrites.is_some_and(|check| check()) {
            return Ok((parsed, ToolMode::Exclusive));
        }
        Ok((parsed, classify(check, &args)))
    }
}
