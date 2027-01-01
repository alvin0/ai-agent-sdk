use crate::{model::Message, run_engine::tool_policy};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub(in crate::run_engine) structured_output: bool,
    #[serde(default)]
    pub(in crate::run_engine) mode: crate::run_engine::deep::Mode,
    pub(in crate::run_engine) provider: String,
    pub(in crate::run_engine) model: String,
    pub(in crate::run_engine) trace_id: String,
    pub(in crate::run_engine) turn: u32,
    pub(in crate::run_engine) max_parallel: u64,
    pub(in crate::run_engine) max_turns: Option<u64>,
    #[serde(default)]
    pub(in crate::run_engine) finalize_steps: u8,
    /// The caller of a turn confirms a forced answer itself. Only these tools run meanwhile.
    #[serde(default)]
    pub(in crate::run_engine) finalize_tools: Option<Vec<String>>,
    pub(in crate::run_engine) user_input: Option<crate::run_engine::deep::clarification::Policy>,
    pub(in crate::run_engine) max_tool_calls: Option<f64>,
    pub(in crate::run_engine) max_tool_result_bytes: Option<u64>,
    pub(in crate::run_engine) max_tool_duration: Option<crate::run_engine::tool_deadline::PipelineDeadline>,
    #[serde(default)]
    pub(in crate::run_engine) spill_tool_output: bool,
    pub(in crate::run_engine) max_tool_result_tokens: Option<crate::run_engine::tool_result::TokenLimit>,
    #[serde(default)]
    pub(in crate::run_engine) tool_budget_policy: crate::run_engine::step_budget::ToolBudgetPolicy,
    pub(in crate::run_engine) tools: Vec<ToolRegistration>,
    #[serde(default)]
    pub(in crate::run_engine) legacy_tool_errors: bool,
    #[serde(default)]
    pub(in crate::run_engine) custom_tool_errors: bool,
    #[serde(default)]
    pub(in crate::run_engine) use_tool_scheduler: bool,
    #[serde(default = "emit_events")]
    pub(in crate::run_engine) emit_events: bool,
    #[serde(default)]
    pub(in crate::run_engine) hooks: HookConfig,
    #[serde(default)]
    pub(in crate::run_engine) model_limits: crate::run_engine::turn::ModelLimits,
    #[serde(default)]
    pub(in crate::run_engine) approval_broker: bool,
    #[serde(default)]
    pub(in crate::run_engine) tool_policy: Vec<tool_policy::Callback>,
    pub(in crate::run_engine) history: Vec<std::sync::Arc<Message>>,
}

impl Config {
    pub(in crate::run_engine) fn valid(&self) -> bool {
        !(self.turn == 0
            || self.finalize_steps > 8
            || self
                .user_input
                .is_some_and(|policy| self.mode == crate::run_engine::deep::Mode::Basic || !policy.valid())
            || (self.mode == crate::run_engine::deep::Mode::DeepHumanInLoop && self.user_input.is_none())
            || !(1..=9_007_199_254_740_991).contains(&self.max_parallel)
            || !self.model_limits.valid()
            || self
                .max_turns
                .is_some_and(|limit| !(1..=9_007_199_254_740_991).contains(&limit))
            || self
                .max_tool_result_bytes
                .is_some_and(|limit| !(1..=9_007_199_254_740_991).contains(&limit))
            || self
                .max_tool_calls
                .is_some_and(|limit| !limit.is_finite() || limit < 1.0 || limit.fract() != 0.0)
            || (!self.use_tool_scheduler && (!self.tool_policy.is_empty() || self.approval_broker)))
    }
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine) struct HookConfig {
    #[serde(skip)]
    pub(in crate::run_engine) projection: crate::memory::archive::Projection,
    #[serde(skip)]
    pub(in crate::run_engine) before_model: bool,
    #[serde(default)]
    pub(in crate::run_engine) after_tool_batch: bool,
    #[serde(default)]
    pub(in crate::run_engine) before_step: bool,
    #[serde(default)]
    pub(in crate::run_engine) on_request_error: bool,
    #[serde(default)]
    pub(in crate::run_engine) checkpoint: bool,
    #[serde(default, alias = "checkpointModel")]
    pub(in crate::run_engine) caller_snapshot: bool,
    #[serde(default)]
    pub(in crate::run_engine) before_completion: bool,
    #[serde(default)]
    pub(in crate::run_engine) on_turn_end: bool,
    #[serde(default)]
    pub(in crate::run_engine) terminal_recovery: bool,
}

impl HookConfig {
    pub(in crate::run_engine) fn checkpoints_model(self) -> bool {
        self.checkpoint
            || self.caller_snapshot
            || self.before_model
            || self.projection != crate::memory::archive::Projection::Disabled
    }

    // Caller journals observe these snapshots even without optional user hooks.
    pub(in crate::run_engine) fn needs_before_step(self) -> bool {
        self.before_step || self.caller_snapshot || self.projection != crate::memory::archive::Projection::Disabled
    }

    pub(in crate::run_engine) fn needs_turn_end(self) -> bool {
        self.on_turn_end || self.caller_snapshot
    }
}

#[derive(Clone)]
pub(in crate::run_engine) enum ToolRegistration {
    Managed(crate::team::managed_catalog::Tool),
    Name(String),
    Callback(CallbackRegistration),
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine) struct CallbackRegistration {
    name: String,
    classify_concurrency: bool,
    #[serde(default)]
    budget_exempt: bool,
    #[serde(default)]
    completion_exempt: bool,
    #[serde(default)]
    awaits_person: bool,
    #[serde(rename = "timeoutMs")]
    timeout: Option<super::super::tool_deadline::BodyDeadline>,
    max_output_tokens: Option<crate::run_engine::tool_result::TokenLimit>,
}

impl<'de> Deserialize<'de> for ToolRegistration {
    fn deserialize<D: serde::Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
        struct RegistrationVisitor;
        impl<'de> Visitor<'de> for RegistrationVisitor {
            type Value = ToolRegistration;

            fn expecting(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                output.write_str("a tool name or callback descriptor")
            }

            fn visit_str<E: serde::de::Error>(self, name: &str) -> Result<Self::Value, E> {
                Ok(ToolRegistration::Name(name.into()))
            }

            fn visit_string<E: serde::de::Error>(self, name: String) -> Result<Self::Value, E> {
                Ok(ToolRegistration::Name(name))
            }

            fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
                CallbackRegistration::deserialize(MapAccessDeserializer::new(map)).map(ToolRegistration::Callback)
            }
        }
        decoder.deserialize_any(RegistrationVisitor)
    }
}

pub(in crate::run_engine) struct ToolDescriptor {
    pub(in crate::run_engine) name: String,
    pub(in crate::run_engine) classify: bool,
    pub(in crate::run_engine) awaits_person: bool,
    pub(in crate::run_engine) timeout: Option<super::super::tool_deadline::BodyDeadline>,
    pub(in crate::run_engine) max_output_tokens: Option<crate::run_engine::tool_result::TokenLimit>,
    pub(in crate::run_engine) budget_exempt: bool,
    pub(in crate::run_engine) completion_exempt: bool,
    pub(in crate::run_engine) control: Option<crate::team::managed_catalog::Tool>,
}

impl ToolRegistration {
    pub(in crate::run_engine) fn callback(
        name: String,
        timeout_ms: Option<f64>,
        budget: crate::run_engine::agent::ToolBudget,
    ) -> Self {
        Self::Callback(CallbackRegistration {
            name,
            classify_concurrency: true,
            budget_exempt: budget.exempt,
            completion_exempt: budget.completion_exempt,
            awaits_person: budget.awaits_person,
            timeout: timeout_ms.and_then(super::super::tool_deadline::BodyDeadline::new),
            max_output_tokens: budget
                .max_output_tokens
                .map(crate::run_engine::tool_result::TokenLimit::from),
        })
    }

    pub(in crate::run_engine) fn generated_skill(&self, names: &[String]) -> bool {
        match self {
            Self::Name(name) => names.contains(name),
            Self::Managed(_) => false,
            Self::Callback(callback) => names.contains(&callback.name),
        }
    }

    pub(in crate::run_engine) fn inheritable(&self, lead_only: &std::collections::BTreeSet<String>) -> bool {
        match self {
            Self::Name(name) => crate::team::worker_access_name(name, lead_only.contains(name)),
            Self::Managed(_) => false,
            Self::Callback(callback) => {
                !callback.awaits_person
                    && crate::team::worker_access_name(&callback.name, lead_only.contains(&callback.name))
            }
        }
    }

    pub(in crate::run_engine) fn descriptor(self) -> ToolDescriptor {
        match self {
            Self::Name(name) => ToolDescriptor {
                name,
                classify: true,
                budget_exempt: false,
                completion_exempt: false,
                awaits_person: false,
                timeout: None,
                max_output_tokens: None,
                control: None,
            },
            Self::Managed(tool) => ToolDescriptor {
                name: tool.name().into(),
                classify: false,
                budget_exempt: tool.budget_exempt(),
                completion_exempt: false,
                awaits_person: false,
                timeout: None,
                max_output_tokens: None,
                control: Some(tool),
            },
            Self::Callback(CallbackRegistration {
                name,
                classify_concurrency,
                budget_exempt,
                completion_exempt,
                awaits_person,
                timeout,
                max_output_tokens,
            }) => ToolDescriptor {
                name,
                classify: classify_concurrency,
                budget_exempt,
                completion_exempt,
                awaits_person,
                timeout,
                max_output_tokens,
                control: None,
            },
        }
    }
}

const fn emit_events() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::ToolRegistration;

    #[test]
    fn decodes_fractional_tool_timeout_without_untagged_buffering() -> Result<(), serde_json::Error> {
        let tool: ToolRegistration =
            serde_json::from_str(r#"{"name":"search","classifyConcurrency":false,"timeoutMs":12.5}"#)?;
        let descriptor = tool.descriptor();
        assert_eq!(descriptor.name, "search");
        assert_eq!(serde_json::to_value(descriptor.timeout)?, 12.5);
        Ok(())
    }
}
