use super::HostOutcome;
use crate::{
    run_engine::{
        Reason,
        agent::{Error, Response},
    },
    team::member_support::{WakeAnswer, wake_error},
};

impl WakeAnswer for &Response {
    type Reason = &'static str;
    type Text = String;
    type Error = std::convert::Infallible;

    fn yielded(&self) -> Result<bool, Self::Error> {
        Ok(self.outcome.turn.facts.yielded == Some(true))
    }
    fn reason(&self) -> Result<Self::Reason, Self::Error> {
        Ok(self.outcome.turn.facts.reason.name())
    }
    fn incomplete(&self) -> Result<bool, Self::Error> {
        Ok(!self.outcome.completed)
    }
    fn is(&self, reason: &Self::Reason, kind: &str) -> Result<bool, Self::Error> {
        Ok(*reason == kind)
    }
    fn failure(&self) -> Result<Option<Self::Text>, Self::Error> {
        Ok(match &self.outcome.turn.facts.reason {
            Reason::Error { failure } => Some(failure.message.clone()),
            _ => None,
        })
    }
    fn describe(&self, reason: Self::Reason, (start, _, end): (&str, &str, &str)) -> Result<String, Self::Error> {
        Ok(format!("{start}{reason}{end}"))
    }
}

impl HostOutcome {
    /// Convert a full session response to its team answer, preserving partial text on failure.
    pub fn from_response(answer: &Result<Response, Error>) -> Self {
        let response = match answer {
            Err(error) => return Self::remote(false, None, Some(error.to_string())),
            Ok(response) => response,
        };
        let Ok(failure) = wake_error(response);
        let text = (failure.is_none() || !response.text.is_empty()).then(|| response.text.clone().into());
        let mut outcome = Self::remote(failure.is_none(), text, failure);
        outcome.structured = response
            .outcome
            .completion
            .as_ref()
            .map(|value| serde_json::json!(value));
        outcome
    }
}
