//! Publish the current request, team, and observer operation facts.
use super::{Action, Effect, ProviderContext, Publication, Response, SpanHandle, TerminalFault};

impl Publication<'_> {
    pub(in crate::run_engine::session) fn refused_by_hook(&self) -> bool {
        self.admission_failure
            .as_ref()
            .is_some_and(|failure| !failure.aborted && failure.code == crate::run_engine::ModelFailure::HOOK_STOP)
    }

    /// Unobserved workers have no JS response consumer. The coordinator
    /// commits their typed terminal record and supplies awaitWorker later.
    /// Keep ordinary publications for errors and hooks.
    pub(in crate::run_engine::session) fn member_json(&self, private: bool) -> Result<String, super::WireFault> {
        if private
            && self.response.is_some()
            && self.failure.is_none()
            && !self.events_ready
            && self.events.is_none()
            && self.hook_failures.is_empty()
            && self.observations.is_empty()
            && self.admission_failure.is_none()
        {
            return Ok(r#"{"settled":true,"step":{"effects":[]}}"#.into());
        }
        self.protected_json()
    }

    pub(in crate::run_engine::session) fn model_request(&self) -> bool {
        self.step.effects.iter().any(|effect| {
            matches!(
                effect,
                Effect::Model { .. } | Effect::CheckpointModel { .. } | Effect::Maintain { .. }
            )
        })
    }

    pub(in crate::run_engine::session) fn team_terminal(
        &self,
    ) -> Option<super::super::team_sessions::timeline::Terminal> {
        self.response.as_ref().map(Response::team_terminal).or_else(|| {
            let failure = self.admission_failure.as_ref()?;
            super::super::team_sessions::timeline::Terminal::refused(&failure.report, failure.aborted)
        })
    }

    pub(in crate::run_engine::session) fn dispatched_model(&self) -> bool {
        self.step
            .effects
            .iter()
            .any(|effect| matches!(effect, Effect::Model { .. } | Effect::DispatchModel { .. }))
    }

    pub(in crate::run_engine::session) fn with_observation(
        mut self,
        actions: Vec<Action>,
        forget: Vec<SpanHandle>,
        provider: Option<ProviderContext>,
    ) -> Self {
        self.observations = actions;
        self.forget_spans = forget;
        if provider.is_some() && self.dispatched_model() {
            self.step.plan = None;
        }
        self.provider_scope = provider;
        self
    }

    pub(in crate::run_engine::session) fn with_root_correlation(
        mut self,
        correlation: Option<crate::run_engine::observation::Correlation>,
    ) -> Self {
        self.root_correlation = correlation;
        self
    }

    pub(in crate::run_engine::session) fn with_audit_failure(mut self, audit_failed: bool) -> Self {
        if self.failure.is_none() && self.response.is_some() && audit_failed {
            self.failure = Some(TerminalFault::AuditUnavailable);
        }
        self
    }

    pub(in crate::run_engine::session) fn worker_terminal(
        &self,
    ) -> Option<super::super::managed_members::WorkerTerminal> {
        let fault = self.failure.as_ref();
        let ended = self.response.as_ref();
        ended.map(|response| response.worker_terminal(fault)).or_else(|| {
            let failure = self.admission_failure.as_ref()?;
            Some(super::super::managed_members::WorkerTerminal {
                reason: if failure.aborted {
                    crate::run_engine::Reason::Aborted
                } else {
                    crate::run_engine::Reason::Error {
                        failure: crate::run_engine::ModelFailure::local(&failure.code, failure.message.clone()),
                    }
                },
                error: None,
                text: String::new(),
                completed: false,
                yielded: false,
                timeout_ms: None,
                structured: None,
            })
        })
    }
}

impl super::JsonSession {
    pub(in crate::run_engine::session) fn estimation_wave(
        request: super::super::usage_policy::Request<'_>,
    ) -> Publication<'_> {
        Publication {
            estimate_usage: Some(request),
            ..Publication::control()
        }
    }
}

pub(in crate::run_engine::session) fn owned(
    value: Publication<'_>,
) -> Result<super::super::agent::Packet, super::WireFault> {
    use super::super::agent;
    use crate::run_engine::host_plan::publication::Refusal;
    let mut effects = value.step.effects.to_vec();
    let hook = value.hook_timing.map(|timing| {
        Box::new(agent::HookFrame {
            snapshot: value.snapshot.map(agent::HookSnapshot::capture).unwrap_or_default(),
            timing: Some(timing),
            finalizing: value.finalizing,
            cancel: Default::default(),
        })
    });
    if let Some(turn) = &value.turn_outcome {
        for effect in &mut effects {
            if let Some(frame) = &hook {
                effect.supply_candidate(turn, &frame.snapshot);
            }
        }
    }
    let refusal = value.admission_failure.and_then(|failure| {
        let report = failure.typed?;
        let Ok(kind) = Refusal::classify(
            false,
            || Ok::<_, std::convert::Infallible>(failure.aborted),
            Some(&failure.code),
        );
        let error = if kind == Refusal::Aborted {
            agent::Error::Cancelled {
                reason: failure.message,
            }
        } else if matches!(kind, Refusal::Stopped | Refusal::Switch) {
            agent::Error::Hook {
                code: failure.code,
                message: failure.message,
            }
        } else {
            agent::Error::model(failure.code, failure.message)
        };
        Some(agent::End {
            published: None,
            report,
            result: Err(error),
        })
    });
    Ok(agent::Packet {
        hook,
        estimate_usage: value.estimate_usage.map(|request| request.owned()),
        effects,
        events: value.typed,
        model_wait_ms: value.model_wait_ms,
        end: value
            .response
            .map(|response| agent::End::capture(response, value.failure.as_ref()))
            .or(refusal),
    })
}
