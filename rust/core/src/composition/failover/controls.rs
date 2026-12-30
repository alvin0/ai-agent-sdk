//! Switch notifications, optional user policy and callback failure handling.
use super::{Candidate, Duration, Error, cooldown, requested};
use crate::routing::{FailoverClassification, classify_failure};
use std::{
    collections::HashSet,
    panic::{AssertUnwindSafe, catch_unwind},
};

type Callback<T> = Box<dyn Fn(&Error) -> Result<T, String> + Send + Sync>;
type Observer = Box<dyn Fn(FailoverEvent<'_>) -> Result<(), String> + Send + Sync>;

/// An eligible failure, delivered after applying the cooldown and before opening another member.
pub struct FailoverEvent<'a> {
    /// Logical route selected by the caller.
    pub provider: &'a str,
    /// Failed member id.
    pub from: &'a str,
    /// Next member id, absent when the group is exhausted.
    pub to: Option<&'a str>,
    /// The original model failure.
    pub failure: &'a Error,
    /// Actual cooldown applied after bounding the requested duration.
    pub cooldown: Duration,
}

/// Per-group policy shared by all runtime sessions. Callbacks are synchronous and
/// run outside the cooldown lock. A custom predicate cannot override cancellation.
#[derive(Default)]
pub struct FailoverPolicy {
    pub(super) ids: Option<Vec<String>>,
    eligible: Option<Callback<bool>>,
    delay: Option<Callback<Duration>>,
    notify: Option<Observer>,
    pub(super) clock: Option<Box<dyn Fn() -> Duration + Send + Sync>>,
}

impl FailoverPolicy {
    /// Default to the SDK failure classification, provider retry-after and a monotonic clock.
    pub fn new() -> Self {
        Self::default()
    }

    /// Use one distinct name per member. Defaults to provider names.
    pub fn member_ids(mut self, ids: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.ids = Some(ids.into_iter().map(Into::into).collect());
        self
    }

    /// Supply a monotonic clock for cooldowns. The epoch can be arbitrary.
    pub fn now(mut self, clock: impl Fn() -> Duration + Send + Sync + 'static) -> Self {
        self.clock = Some(Box::new(clock));
        self
    }

    /// Override eligibility before output starts. Failed predicates decline failover.
    pub fn should_failover(mut self, test: impl Fn(&Error) -> Result<bool, String> + Send + Sync + 'static) -> Self {
        self.eligible = Some(Box::new(test));
        self
    }

    /// Override the default delay. A failed callback requests zero delay.
    pub fn cooldown(mut self, delay: impl Fn(&Error) -> Result<Duration, String> + Send + Sync + 'static) -> Self {
        self.delay = Some(Box::new(delay));
        self
    }

    /// Observe every switch, including group exhaustion. Notification failures are isolated.
    pub fn on_failover(
        mut self,
        notify: impl Fn(FailoverEvent<'_>) -> Result<(), String> + Send + Sync + 'static,
    ) -> Self {
        self.notify = Some(Box::new(notify));
        self
    }

    pub(super) fn validate(&self, candidates: &[Candidate]) -> Result<(), Error> {
        if let Some(ids) = &self.ids
            && ids.len() != candidates.len()
        {
            return Err(Error::config("failover requires one id per member"));
        }
        let distinct = match &self.ids {
            Some(ids) => ids.iter().collect::<HashSet<_>>().len(),
            None => candidates
                .iter()
                .map(|candidate| &candidate.provider)
                .collect::<HashSet<_>>()
                .len(),
        };
        if distinct != candidates.len() {
            return Err(Error::config(crate::routing::DISTINCT_MEMBERS));
        }
        Ok(())
    }

    pub(super) fn eligible(&self, code: &str, error: &Error) -> bool {
        let Some(test) = &self.eligible else {
            return classify_failure(code) != FailoverClassification::Ineligible;
        };
        crate::routing::eligibility(invoke(|| test(error)))
    }

    pub(super) fn delay(&self, code: &str, error: &Error) -> Result<f64, ()> {
        match &self.delay {
            Some(delay) => invoke(|| delay(error)).map(|time| time.as_secs_f64() * 1000.0),
            None => Ok(cooldown(code, requested(error))),
        }
    }

    pub(super) fn name<'a>(&'a self, group: &'a super::Group, member: u32) -> Option<&'a str> {
        let index = usize::try_from(member).ok()?;
        if let Some(ids) = &self.ids {
            return ids.get(index).map(String::as_str);
        }
        Some(&group.candidates.get(index)?.provider)
    }
}

impl super::Probe {
    pub(super) fn notify(&self, index: u32, failure: &Error, delay: f64) {
        let policy = &self.group.policy;
        let Some(observer) = &policy.notify else {
            return;
        };
        let Some(from) = policy.name(&self.group, index) else {
            return;
        };
        let next = self.remaining.as_ref().and_then(|items| items.as_slice().first());
        let event = FailoverEvent {
            provider: &self.request.provider,
            from,
            to: next.and_then(|id| policy.name(&self.group, *id)),
            failure,
            cooldown: Duration::try_from_secs_f64(delay / 1000.0).unwrap_or_default(),
        };
        let _ = invoke(|| observer(event));
    }
}

fn invoke<T>(callback: impl FnOnce() -> Result<T, String>) -> Result<T, ()> {
    catch_unwind(AssertUnwindSafe(callback))
        .ok()
        .and_then(Result::ok)
        .ok_or(())
}
