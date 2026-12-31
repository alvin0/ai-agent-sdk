//! Missing usage on the typed path enters the same pending receipt as a wire model report.
use super::super::{
    model_call::model_call,
    usage_policy::{Reply, Request},
};
use super::{Coverage, Error, JsonSession, Moment, Receipts, Resume, Usage};
use crate::run_engine::{
    Completion, Fault, Phase,
    usage_policy::{Config, Estimate, Mode},
    wire::WireFault,
};
use std::time::Duration;

/// Missing-usage policy for a session. Defaults to preserving incomplete evidence.
#[derive(Clone, Copy, Debug, Default)]
pub struct UsageSettings(pub(in crate::run_engine::session) Option<Config>);

impl UsageSettings {
    /// Require complete provider usage. No estimator will be requested.
    pub fn fail() -> Self {
        Self(Some(Config::new(Mode::Fail, None)))
    }

    /// Request an estimate for incomplete evidence, with a default deadline of thirty seconds.
    pub fn estimate(id: &str, timeout: Option<Duration>) -> Result<Self, Error> {
        crate::accounting::delivery::estimator_id(id).map_err(Error::config)?;
        let milliseconds = timeout
            .map(|d| u32::try_from(d.as_nanos().div_ceil(1_000_000)))
            .transpose()
            .map_err(|_| Error::config("estimateTimeoutMs exceeds the timer range"))?;
        let config = Config::new(Mode::Estimate, milliseconds);
        if !config.validate() {
            return Err(Error::config("invalid estimation deadline"));
        }
        Ok(Self(Some(config)))
    }
}

/// Evidence for one usage callback before any estimates are merged.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct UsageEstimationReport {
    /// Identifier of the current run.
    pub run_id: String,
    /// Logical model call, including all its physical attempts.
    pub model_call_id: String,
    /// Route of the caller's request, or None if the request never reached a provider.
    pub provider: Option<String>,
    /// Resolved model, when known.
    pub model: Option<String>,
    /// Completeness of the bill.
    pub coverage: Coverage,
    /// Counters reported by the provider. Unknown counters remain absent.
    pub reported: Usage,
    /// Physical attempts in dispatch order. Empty for models without transport instrumentation.
    pub attempts: Vec<super::AttemptUsage>,
}

/// The engine needs an estimate before releasing the pending model receipt.
pub struct EstimateUsage {
    /// Local model report for the estimator.
    pub report: UsageEstimationReport,
    /// Separate duration for this callback, normally 30 seconds.
    pub timeout: Duration,
}

impl Request<'_> {
    pub(in crate::run_engine::session) fn owned(self) -> Box<EstimateUsage> {
        let call = self.report;
        Box::new(EstimateUsage {
            report: UsageEstimationReport {
                run_id: call.run_id.clone(),
                model_call_id: call.model_call_id.clone(),
                provider: call.provider.clone(),
                model: call.model.clone(),
                coverage: call.coverage,
                reported: Usage::from(&call.reported),
                attempts: call.bills().collect(),
            },
            timeout: Duration::from_millis(u64::from(self.milliseconds)),
        })
    }
}

impl Receipts {
    pub(in crate::run_engine::session) fn into_estimation(self) -> Result<(Reply, Moment), WireFault> {
        if !self.replies.is_empty() || self.model.is_some() {
            return Err(WireFault::Run(Fault::CompletionKind));
        }
        let value = self.estimate.ok_or(WireFault::Run(Fault::CompletionKind))?;
        Ok((estimated(*value), self.at))
    }

    /// Respond to one pending estimate. Return None on callback failure or timeout.
    pub fn estimated(id: String, result: Option<Usage>, at: Moment) -> Self {
        Self {
            at,
            replies: Vec::new(),
            model: None,
            estimate: Some(Box::new((id, result))),
        }
    }
}

pub(super) fn estimated((model_call_id, result): (String, Option<Usage>)) -> Reply {
    let estimate = result.map_or(Estimate::Failed, |usage| Estimate::Counters {
        counters: Box::new(usage.into()),
    });
    Reply {
        model_call_id,
        estimate,
    }
}

impl Resume {
    pub(in crate::run_engine::session) fn ready_to_bill(&self) -> bool {
        match self.replies.as_slice() {
            [Completion::ModelClosed { .. }] => true,
            [Completion::Model { eof: true, chunks, .. }] => chunks.is_empty(),
            _ => false,
        }
    }

    // The final read or close may carry timing instead of a registry report. Build the
    // same evidence before applying the usage policy, including an invalid last chunk.
    pub(in crate::run_engine::session) fn bill(&mut self, active: &mut super::super::Active) -> Result<(), WireFault> {
        if self.model_report.is_some() || !self.ready_to_bill() {
            return Ok(());
        }
        let Some(timing) = self.model_timing.take() else {
            return Ok(());
        };
        active.run.validate(&self.replies).map_err(WireFault::Run)?;
        let Phase::Model(round) = &mut active.run.phase else {
            return Err(WireFault::Run(Fault::CompletionKind));
        };
        let end = round
            .summary_end(timing.transport.as_ref(), false)
            .map_err(WireFault::Run)?;
        self.model_report = Some(model_call(active, timing, &end));
        Ok(())
    }
}

impl JsonSession {
    pub(in crate::run_engine::session) fn typed_input(&mut self, receipts: Receipts) -> Result<Resume, WireFault> {
        let input = Resume::from(receipts);
        let Some(timing) = &input.model_timing else {
            return Ok(input);
        };
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        if !(self.config.usage_policy.is_some() && input.ready_to_bill())
            && let Some(budget) = &mut active.run.budget.tokens
        {
            budget.begin_charge(&timing.model_call_id);
        }
        Ok(input)
    }
}
