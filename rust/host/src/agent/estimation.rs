//! Keep model requests in this run only when a local estimator needs them.
use super::{Resources, SessionBuilder, agent};
use crate::{Cancel, Error, ModelRequest, Usage};
use std::{future::Future, pin::Pin, time::Duration};

type Pending = Pin<Box<dyn Future<Output = Result<Usage, Error>> + Send>>;

/// What to do when a provider omits counters. Defaults to preserving the incomplete bill.
#[derive(Default)]
pub enum UsagePolicy {
    /// Keep the provider's evidence and mark it incomplete.
    #[default]
    Warn,
    /// Reject a result without complete usage.
    Fail,
    /// Ask a local estimator for missing counters. A failed estimate rejects the result.
    Estimate(UsageEstimator),
}

/// Input for a local estimator. The request is not retained in the report.
#[non_exhaustive]
pub struct UsageEstimationInput {
    /// Model request including the projected messages and tool definitions.
    pub request: ModelRequest,
    /// Provider evidence before estimating missing fields.
    pub report: agent::UsageEstimationReport,
    /// Cancelled on shutdown, timeout or completion of the estimate.
    pub cancel: Cancel,
}

impl UsageEstimationInput {
    /// Run that owns this estimate.
    pub fn run_id(&self) -> &str {
        &self.report.run_id
    }

    /// Logical call id shared by all attempts.
    pub fn model_call_id(&self) -> &str {
        &self.report.model_call_id
    }

    /// Provider recorded for the estimated call. Absent before route selection.
    pub fn provider(&self) -> Option<&str> {
        self.report.provider.as_deref()
    }

    /// Model recorded for the estimated call. Absent before model selection.
    pub fn model(&self) -> Option<&str> {
        self.report.model.as_deref()
    }
}

/// A named asynchronous estimator. Estimates are never billed as provider counters.
pub struct UsageEstimator {
    id: String,
    timeout: Option<Duration>,
    call: Box<dyn Fn(UsageEstimationInput) -> Pending + Send + Sync>,
}

impl UsageEstimator {
    /// Register a local callback with a nonempty id and a default timeout of 30 seconds.
    pub fn new<F, Fut>(id: impl Into<String>, callback: F) -> Self
    where
        F: Fn(UsageEstimationInput) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Usage, Error>> + Send + 'static,
    {
        Self {
            id: id.into(),
            timeout: None,
            call: Box::new(move |input| Box::pin(callback(input))),
        }
    }

    /// Stable estimator name reported with estimated usage.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Invoke the callback directly, for instance when composing two estimators.
    /// A session supplies cancellation and applies the policy deadline.
    pub fn estimate(
        &self,
        input: UsageEstimationInput,
    ) -> impl Future<Output = Result<Usage, Error>> + Send + 'static + use<> {
        (self.call)(input)
    }

    /// Change the separate post-response deadline. Defaults to 30 seconds.
    pub fn timeout(mut self, duration: Duration) -> Self {
        self.timeout = Some(duration);
        self
    }
}

impl SessionBuilder {
    /// Select the missing usage policy for this conversation. Defaults to UsagePolicy::Warn.
    pub fn usage_policy(mut self, policy: UsagePolicy) -> Self {
        self.usage = policy;
        self
    }
}

impl UsagePolicy {
    /// The installed callback, absent when missing counters are accepted or refused.
    pub fn estimator(&self) -> Option<&UsageEstimator> {
        if let Self::Estimate(estimator) = self {
            Some(estimator)
        } else {
            None
        }
    }

    pub(super) fn bind(self, settings: &mut agent::Definition) -> Result<Option<UsageEstimator>, Error> {
        let callback = match self {
            Self::Warn => None,
            Self::Fail => {
                settings.usage_policy = agent::UsageSettings::fail();
                None
            }
            Self::Estimate(estimator) => {
                settings.usage_policy = agent::UsageSettings::estimate(&estimator.id, estimator.timeout)?;
                Some(estimator)
            }
        };
        Ok(callback)
    }
}

struct Scope(Cancel);

impl Drop for Scope {
    fn drop(&mut self) {
        self.0.cancel("usage estimation scope closed");
    }
}

type Estimate = Pin<Box<dyn Future<Output = (String, Option<Usage>)> + Send>>;

#[derive(Default)]
pub(super) struct Estimation {
    pending: Option<Estimate>,
    pub(super) request: Option<Box<ModelRequest>>,
    pub(super) due: Option<Box<agent::EstimateUsage>>,
}

impl Estimation {
    pub(super) fn capture(&mut self, host: &Resources, request: &ModelRequest) {
        if host.estimator.is_some() || host.accounting.is_some() {
            self.request = Some(Box::new(request.clone()));
        }
    }

    pub(super) fn active(&self) -> bool {
        self.pending.is_some() || self.due.is_some()
    }

    pub(super) async fn perform(&mut self, host: &Resources) -> Result<agent::Receipts, Error> {
        if self.pending.is_none() {
            self.pending = Some(self.start(host)?);
        }
        let (id, result) = self
            .pending
            .as_mut()
            .ok_or_else(|| Error::host("missing estimate task"))?
            .await;
        self.pending = None;
        Ok(agent::Receipts::estimated(id, result, host.clock.now()))
    }

    fn start(&mut self, host: &Resources) -> Result<Estimate, Error> {
        let due = self
            .due
            .take()
            .ok_or_else(|| Error::host("missing usage estimate request"))?;
        let estimator = host
            .estimator
            .as_ref()
            .ok_or_else(|| Error::host("missing usage estimator"))?;
        let request = self
            .request
            .take()
            .ok_or_else(|| Error::host("missing model request"))?;
        let id = due.report.model_call_id.clone();
        let timeout = due.timeout;
        let scope = Scope(Cancel::new());
        let task = estimator.estimate(UsageEstimationInput {
            request: *request,
            report: due.report,
            cancel: scope.0.clone(),
        });
        Ok(Box::pin(async move {
            let result = match tokio::time::timeout(timeout, task).await {
                Ok(result) => result.ok(),
                Err(_) => {
                    scope.0.cancel("usage estimation deadline exceeded");
                    None
                }
            };
            (id, result)
        }))
    }
}
