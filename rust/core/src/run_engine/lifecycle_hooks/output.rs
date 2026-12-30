//! Admit the fields selected for one event without losing invalid nulls.
use super::{Decision, Event, value::Replacement};
use serde::{Deserialize, Deserializer};

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Output {
    #[serde(skip)]
    pub(super) arguments: Option<serde_json::Value>,
    #[serde(skip)]
    pub(super) blocks: Option<Vec<crate::model::ContentBlock>>,
    #[serde(rename = "continue")]
    #[serde(default, deserialize_with = "present")]
    pub(super) proceed: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub(super) stop_reason: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub(super) system_message: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub(super) additional_context: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub(super) decision: Option<Decision>,
    #[serde(default, deserialize_with = "present")]
    pub(super) reason: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub(super) updated_prompt: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub(super) updated_args: Option<Replacement>,
    #[serde(default, deserialize_with = "present")]
    pub(super) updated_result: Option<Replacement>,
    #[serde(default, deserialize_with = "present")]
    pub(super) custom_instructions: Option<String>,
}

fn present<'de, D, T>(value: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(value).map(Some)
}

impl Output {
    pub(super) fn validate(&self, event: Event, background: bool) -> Result<(), &'static str> {
        if background {
            return Ok(());
        }
        if self.decision.is_some_and(|decision| !event.permits(decision)) {
            return Err("invalid hook decision");
        }
        Ok(())
    }
}
