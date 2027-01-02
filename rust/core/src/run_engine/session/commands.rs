//! Checked wire commands shared by direct and managed runs.
use super::{Input, Stamp, TraceDetails, observe, usage_policy};
use crate::run_engine::{self as engine, Completion, report::ModelRecord};
use serde::Deserialize;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Route {
    pub(super) provider: String,
    pub(super) model: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct PriorUsage {
    pub(super) usage_required: bool,
    pub(super) usage_unavailable: bool,
    pub(super) model_call_id: String,
}

impl PriorUsage {
    pub(super) fn apply(self, run: &mut engine::AgentRun) {
        match AccountingStop::select(self.usage_required, self.usage_unavailable) {
            Some(AccountingStop::Required) => run.usage_required = true,
            Some(AccountingStop::Unavailable) => {
                run.token_stop = Some(engine::token_budget::Stop::Unavailable {
                    model_call_id: self.model_call_id,
                })
            }
            None => {}
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Start {
    pub(super) usage_stop: Option<PriorUsage>,
    #[serde(skip)]
    pub(super) direct_program: Option<Box<super::agent::programs::Direct>>,
    pub(super) caller_tools: Option<Vec<CallerTool>>,
    pub(super) projected_tools: Option<Vec<super::ToolRegistration>>,
    pub(super) callback_facts: Option<super::lifecycle::Bindings>,
    pub(super) model_host: Option<ModelHost>,
    pub(super) pressure: Option<engine::maintenance_rounds::PressureKey>,
    #[serde(default, deserialize_with = "super::input::present")]
    pub(super) input: Option<Input>,
    pub(super) lifecycle: Option<super::lifecycle::Identity>,
    #[serde(skip)]
    pub(super) lifecycle_delivery: Option<engine::lifecycle_hooks::admission::Delivery>,
    pub(super) run_id: String,
    #[serde(deserialize_with = "engine::trace::label")]
    pub(super) trace_id: String,
    #[serde(default, deserialize_with = "engine::trace::optional_label")]
    pub(super) report_trace_id: Option<String>,
    #[serde(default)]
    pub(super) structured_output: bool,
    #[serde(default)]
    pub(super) native_tools: bool,
    #[serde(default)]
    pub(super) tools_disabled: bool,
    #[serde(default)]
    pub(super) validate_output: bool,
    pub(super) span_id: Option<String>,
    pub(super) route: Option<Route>,
    #[serde(default)]
    pub(super) encoded_history: bool,
    #[serde(default)]
    pub(super) retain_messages: bool,
    #[serde(default)]
    pub(super) trace_details: TraceDetails,
    pub(super) observation: Option<observe::Start>,
    pub(super) request_limit: Option<engine::model_request_limit::Limit>,
    #[serde(default)]
    pub(super) strict_input: engine::model_modality::StrictInput,
    #[serde(default)]
    pub(super) source_failed: bool,
    #[serde(default)]
    pub(super) prepare_tool_sources: bool,
    pub(super) session_sources: Option<SourceCapabilities>,
    #[serde(default)]
    pub(super) capture_request_catalog: bool,
    #[serde(default)]
    pub(super) owned_signal: bool,
    /// Somebody receives the events of the run and can react to them.
    #[serde(default)]
    pub(super) listens: bool,
    /// The caller had aborted before the run began.
    pub(super) aborted: Option<CutOff>,
    #[serde(default)]
    pub(super) resolve_program_contexts: bool,
    pub(super) programs: Option<engine::program::Config>,
    pub(super) memory_binding: Option<MemoryBinding>,
    pub(super) stamp: Stamp,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct MemoryBinding {
    pub(super) config: super::runtime_memory::Config,
    pub(super) agent_id: String,
    pub(super) conversation_id: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Resume {
    #[serde(skip)]
    pub(super) registry_changed: bool,
    pub(super) background: Option<crate::run_engine::lifecycle_hooks::dispatch::Background>,
    pub(super) replies: Vec<Completion>,
    pub(super) estimated_usage: Option<usage_policy::Reply>,
    pub(super) observation: Option<engine::observation::wave::Replies>,
    pub(super) provider_sequence: Option<engine::observation::LeaseReceipt>,
    pub(super) stamp: Stamp,
    #[serde(default)]
    pub(super) model_report: Option<ModelRecord>,
    pub(super) accounting_stop: Option<AccountingStop>,
    #[serde(default)]
    pub(super) model_timing: Option<ModelTiming>,
}

pub(super) use engine::host_plan::read::AccountingStop;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ModelTiming {
    pub(super) transport: Option<engine::report::transport::Transport>,
    pub(super) model_call_id: String,
    pub(super) span_id: String,
    pub(super) started: Stamp,
    pub(super) ended: Stamp,
    pub(super) first_output_ms: Option<f64>,
}

/// The code of the reason, if it has one.
#[derive(Deserialize)]
pub(super) struct CutOff {
    pub(super) code: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct AbortStep {
    pub(super) reaction: Option<engine::abort_moment::Reaction>,
    pub(super) stamp: Stamp,
    pub(super) model_report: Option<ModelRecord>,
    pub(super) model_timing: Option<ModelTiming>,
    pub(super) provider_sequence: Option<engine::observation::LeaseReceipt>,
    pub(super) message: Option<String>,
    pub(super) code: Option<String>,
    /// The names of the errors behind the abort.
    pub(super) cause_types: Option<Vec<String>>,
    #[serde(default)]
    pub(super) teardown_expired: bool,
    /// The host had performed the effects when the abort came.
    #[serde(default)]
    pub(super) performed: bool,
    /// The callback that the abort waited for threw, so the hooks behind it did not start.
    #[serde(default)]
    pub(super) threw: bool,
    #[serde(default)]
    pub(super) sealed: bool,
    #[serde(default)]
    pub(super) before_model_dispatch: bool,
    pub(super) host_failure: Option<HostError>,
    /// The call whose body ignored the abort.
    pub(super) deaf_slot: Option<engine::SlotId>,
    /// The caller had aborted the run before the host failed.
    #[serde(default)]
    pub(super) caller_aborted: bool,
    pub(super) tail: Option<engine::turn::StreamTail>,
}

/// An exception that stopped the exchange between the host and the engine.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct HostError {
    error: u32,
    diagnostic: Option<engine::FailureDiagnostic>,
}

impl HostError {
    pub(super) fn ends_run(self) -> engine::failure_span::HostFailure {
        engine::thrown::Thrown::retained(self.error, self.diagnostic).ends_run(None)
    }
}

/// Facts captured when the caller registers this run's host capabilities.
/// Absence means only the public registry interface is available.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub(super) struct ModelHost {
    pub(super) accounting: bool,
    pub(super) native: bool,
    pub(super) report: bool,
    pub(super) policy: bool,
    pub(super) observer: bool,
    /// The output limit or an input policy needs the checks of the call path.
    pub(super) checked: bool,
    /// The registry must change the request before the adapter gets it.
    #[serde(skip)]
    pub(super) projected: bool,
}

/// Session hosts advertise available callbacks. Direct turns and explicit
/// Cargo commands can still supply the already planned effect flags.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SourceCapabilities {
    skills: bool,
    runtime: bool,
    contexts: bool,
}

impl SourceCapabilities {
    fn plan(&self, programs: bool) -> (bool, bool, bool) {
        (
            self.skills || self.runtime,
            programs,
            programs && (self.runtime || self.contexts),
        )
    }
}

impl Start {
    pub(super) fn admit_sources(&mut self) -> Result<(), engine::Fault> {
        if let Some(facts) = self.session_sources.take() {
            if self.prepare_tool_sources || self.capture_request_catalog || self.resolve_program_contexts {
                return Err(engine::Fault::InvalidConfig);
            }
            (
                self.prepare_tool_sources,
                self.capture_request_catalog,
                self.resolve_program_contexts,
            ) = facts.plan(self.programs.is_some());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::SourceCapabilities;
    #[test]
    fn resolves_dynamic_and_static_program_contexts_only_for_program_runs() {
        for (skills, runtime, contexts, prepare, resolve) in [
            (false, false, false, false, false),
            (false, false, true, false, true),
            (true, false, false, true, false),
            (true, false, true, true, true),
            (false, true, false, true, true),
            (false, true, true, true, true),
            (true, true, false, true, true),
            (true, true, true, true, true),
        ] {
            let facts = SourceCapabilities {
                skills,
                runtime,
                contexts,
            };
            assert_eq!(facts.plan(false), (prepare, false, false));
            assert_eq!(facts.plan(true), (prepare, true, resolve));
        }
    }
}

#[derive(Deserialize)]
pub(super) struct CallerTool {
    pub(super) schema: crate::team::managed_catalog::Schema,
    pub(super) hosted: bool,
}
