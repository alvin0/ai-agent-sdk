//! A run that a hook refused ends before its turn. Its observer hears of the run and of the
//! hooks before the packet that rejects it.
use super::{Host, JsonSession, WireFault, publication, rejection::AdmissionClock};
use crate::run_engine::{
    observation::{Action, SpanHandle, wave::Replies},
    report::{Delivery, Status},
    session::{Stamp, observe},
};

/// A run that does not start.
pub(super) struct Rejected {
    pub(super) clock: AdmissionClock,
    pub(super) status: Status,
    pub(super) code: String,
    pub(super) message: String,
    pub(super) error: Option<u32>,
}

/// The same run while its observer works.
pub(super) struct Unheard {
    run: Box<observe::Run>,
    rejected: Rejected,
}

impl Rejected {
    fn publish<T>(
        self,
        delivery: Delivery,
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let (report, typed) = self.clock.report((self.status, &self.code), delivery, |report| {
            if self.clock.typed {
                return Ok((
                    serde_json::Value::Null,
                    Some(super::super::agent::Report::capture(&report, 0, 0)),
                ));
            }
            serde_json::to_value(report)
                .map(|value| (value, None))
                .map_err(WireFault::Output)
        })?;
        let events = self.clock.publish()?;
        let failures = self.clock.warnings();
        let failure = publication::AdmissionFailure {
            report,
            typed,
            code: self.code,
            message: self.message,
            aborted: self.status == Status::Aborted,
            error: self.error,
        };
        emit(publication::Publication::admission_rejection(failure, events, failures))
    }
}

impl JsonSession {
    pub(super) fn reject<T>(
        &mut self,
        mut rejected: Rejected,
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let Some(mut run) = rejected.clock.observer() else {
            return rejected.publish(Delivery::disabled(), emit);
        };
        let report = rejected
            .clock
            .report((rejected.status, &rejected.code), Delivery::disabled(), |report| {
                serde_json::to_value(report)
            })
            .map_err(WireFault::Output)?;
        let ending = (rejected.status, observe::run_end(false, &report));
        let (start, hooks, skills) = rejected.clock.observed();
        let actions = run.refuse(
            (start, (self.config.mode, self.config.max_turns)),
            (hooks, skills),
            ending,
        )?;
        self.hear_rejection(Unheard { run, rejected }, (actions, Vec::new()), emit)
    }

    fn hear_rejection<T>(
        &mut self,
        mut unheard: Unheard,
        (actions, forget): (Vec<Action>, Vec<SpanHandle>),
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let root = unheard.run.root_correlation();
        if let Some(root) = &root {
            unheard.rejected.clock.follow(root.trace_id());
        }
        if actions.is_empty() {
            let Unheard { run, rejected } = unheard;
            return rejected.publish(run.delivery(), |packet| {
                emit(
                    packet
                        .with_observation(actions, forget, None)
                        .with_root_correlation(root),
                )
            });
        }
        let opening = unheard.run.opening();
        let trace = unheard.rejected.clock.trace().to_owned();
        if let Some(host) = self.lifecycle.as_mut() {
            host.unheard = Some(Box::new(unheard));
        }
        emit(self.observation_wave(actions, forget, (opening, &trace)))
    }

    /// Whether the observer still hears of a run that a hook refused.
    pub(in crate::run_engine::session) fn unheard(&self) -> bool {
        self.lifecycle.as_ref().is_some_and(|host| host.hearing())
    }

    pub(in crate::run_engine::session) fn resume_rejection<T>(
        &mut self,
        (replies, stamp): (Replies, Stamp),
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let unheard = self.lifecycle.as_mut().and_then(|host| host.unheard.take());
        let mut unheard = unheard.ok_or(WireFault::Run(super::Fault::CompletionOrder))?;
        let heard = unheard.run.hear(replies, &stamp)?;
        self.hear_rejection(*unheard, heard, emit)
    }
}

impl Host {
    pub(super) fn hearing(&self) -> bool {
        self.unheard.is_some()
    }
}
