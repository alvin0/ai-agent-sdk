//! Values of the options that a caller leaves out.
pub(super) const fn enable_progress() -> bool {
    true
}

pub(super) const fn default_pending_inputs() -> u64 {
    64
}

pub(super) const fn default_specialty_limit() -> u64 {
    8192
}

pub(super) const fn default_workers() -> u32 {
    crate::team::defaults::MEMBERS - 1
}

pub(super) const fn default_dependency_limit() -> u64 {
    8192
}

pub(super) const fn default_task_limit() -> u64 {
    65_536
}

pub(super) const fn default_message_limit() -> u32 {
    crate::team::defaults::MESSAGE_BYTES
}

use super::{Config, Context, Deserialize, ManagedFault, managed_prompt};
pub(super) fn fresh_context() -> Option<Context> {
    Some(Context::Fresh)
}

pub(super) fn spawn_default<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<Context>, D::Error> {
    let context = serde_json::Value::deserialize(input)?;
    Ok(serde_json::from_value(context).ok())
}

impl Config {
    pub(super) fn validate_metadata(&self) -> Result<(), ManagedFault> {
        let limit = usize::try_from(self.delivery.max_metadata_bytes).unwrap_or(usize::MAX);
        let guidance = managed_prompt::lead_guidance(
            self.delegation_mode,
            self.manual_lead,
            (self.model_tool_surface, self.deny_spawn, self.eager_catalog),
        );
        for (name, text) in [
            ("description", self.lead_description.as_deref().unwrap_or_default()),
            ("instructions", guidance.as_str()),
        ] {
            if crate::js_json_utf16::text_size(text).1 > limit {
                return Err(ManagedFault::Argument {
                    code: "TEAM_METADATA_LIMIT",
                    message: format!("member {name} must not exceed {limit} bytes"),
                });
            }
        }
        Ok(())
    }
}
