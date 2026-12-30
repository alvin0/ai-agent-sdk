//! The packets of a run that has not begun.
use super::{Delivery, Effect, Effects, HookFailure, Publication, Serialize};

impl<'a> Publication<'a> {
    pub(in crate::run_engine::session) fn admission(effects: &'a [Effect]) -> Self {
        Self {
            step: Effects {
                plan: None,
                effects,
                sideband: None,
            },
            ..Self::control()
        }
    }

    pub(in crate::run_engine::session) fn between_hooks(effect: &'a Effect, events: Delivery) -> Self {
        Self {
            events_ready: events.ready,
            typed: events.typed,
            events: events.batch,
            heard: events.ready.then_some(0),
            ..Self::admission(std::slice::from_ref(effect))
        }
    }

    pub(in crate::run_engine::session) fn admission_rejection(
        failure: AdmissionFailure,
        events: Delivery,
        hook_failures: Vec<HookFailure>,
    ) -> Self {
        Self {
            hook_failures,
            turn_pull: true,
            admission_failure: Some(failure),
            events_ready: events.ready,
            typed: events.typed,
            events: events.batch,
            body: events.body,
            ..Self::control()
        }
    }

    pub(super) fn control() -> Self {
        Self {
            admission_failure: None,
            step: Effects {
                plan: None,
                effects: &[],
                sideband: None,
            },
            retire_tool_timers: &[],
            model_tool_slots: None,
            hook_failures: Vec::new(),
            model_wait_ms: None,
            hook_timing: None,
            finalizing: false,
            failure: None,
            hook_aborted: false,
            response: None,
            turn_exit: None,
            turn_pull: false,
            grant: None,
            snapshot: None,
            turn_outcome: None,
            events: None,
            typed: Vec::new(),
            delta: None,
            body: None,
            admission: None,
            events_ready: false,
            heard: None,
            handoff: None,
            notification: None,
            encoded_history: false,
            observations: Vec::new(),
            tool_source_snapshots: None,
            forget_spans: Vec::new(),
            provider_scope: None,
            observation_opening: false,
            observation_trace_id: None,
            root_correlation: None,
            estimate_usage: None,
        }
    }
}

#[derive(Serialize)]
pub(in crate::run_engine::session) struct AdmissionFailure {
    #[serde(skip)]
    pub(in crate::run_engine::session) typed: Option<std::sync::Arc<super::super::agent::Report>>,
    pub(in crate::run_engine::session) report: serde_json::Value,
    pub(in crate::run_engine::session) code: String,
    pub(in crate::run_engine::session) message: String,
    /// The caller cut off the run. The host throws the reason.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(in crate::run_engine::session) aborted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::run_engine::session) error: Option<u32>,
}
