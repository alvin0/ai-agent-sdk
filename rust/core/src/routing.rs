//! Provider failover ordering shared by prepared calls, streams and model discovery.

pub mod constants;

use std::{cmp::Ordering, collections::HashMap};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum FailoverClassification {
    Transient = 0,
    Authentication = 1,
    Quota = 2,
    RateLimit = 3,
    Ineligible = 4,
}

/// Default eligibility and cooldown category for the SDK's normalized failure code.
pub fn classify_failure(code: &str) -> FailoverClassification {
    match code {
        "QUOTA" => FailoverClassification::Quota,
        "RATE_LIMIT" => FailoverClassification::RateLimit,
        "ABORTED" | "MODEL_TEARDOWN_TIMEOUT" | "INVALID_REQUEST" | "CONTEXT_WINDOW_EXCEEDED" => {
            FailoverClassification::Ineligible
        }
        code if has_auth_marker(code) => FailoverClassification::Authentication,
        _ => FailoverClassification::Transient,
    }
}

fn has_auth_marker(code: &str) -> bool {
    ["AUTH", "CREDENTIAL", "TOKEN"]
        .iter()
        .any(|marker| code.contains(marker))
        && !["CONFLICT", "LOCK", "TRANSIENT", "TIMEOUT", "LIMIT"]
            .iter()
            .any(|marker| code.contains(marker))
}

/// Remember the primary error. Only an ineligible first failure stops selection.
pub(crate) struct Failures<T>(Option<T>);

impl<T> Failures<T> {
    pub(crate) fn new() -> Self {
        Self(None)
    }

    pub(crate) fn record(&mut self, failure: T, eligible: bool) -> bool {
        let proceed = self.0.is_some() || eligible;
        self.0.get_or_insert(failure);
        proceed
    }

    pub(crate) fn first(self) -> Option<T> {
        self.0
    }
}

#[derive(Debug, Default)]
struct Cooldown {
    until: f64,
    generation: f64,
}

/// The application owns provider instances. Only indexes and clock samples
/// cross this boundary. Independent calls may hold overlapping snapshots.
#[derive(Debug)]
pub struct FailoverRoutes {
    members: u32,
    cooled: HashMap<u32, Cooldown>,
}

impl FailoverRoutes {
    #[must_use]
    pub fn new(members: u32) -> Self {
        Self {
            members,
            cooled: HashMap::new(),
        }
    }

    /// Ready members preserve registration order. Cooling members follow in
    /// recovery order, with registration order breaking ties.
    #[must_use]
    pub fn order(&self, now: f64) -> Vec<u32> {
        let mut ready = Vec::new();
        let mut cooling = Vec::new();
        for index in 0..self.members {
            let until = self.cooled.get(&index).map_or(0.0, |route| route.until);
            if until <= now {
                ready.push(index);
            } else if until > now {
                cooling.push((index, until));
            }
        }
        cooling.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal));
        ready.extend(cooling.into_iter().map(|(index, _)| index));
        ready
    }

    #[must_use]
    pub fn generation(&self, index: u32) -> f64 {
        if index >= self.members {
            return f64::NAN;
        }
        self.cooled.get(&index).map_or(0.0, |route| route.generation)
    }

    /// A success clears only the cooldown observed when its request started.
    pub fn succeed(&mut self, index: u32, generation: f64) {
        if let Some(route) = self.cooled.get_mut(&index)
            && route.generation == generation
        {
            route.until = 0.0;
        }
    }

    /// Apply the host's cooldown policy and report the delay to its observer.
    /// An invalid clock sample follows JavaScript Math.max's NaN propagation.
    pub fn trip(&mut self, index: u32, now: f64, milliseconds: f64) -> f64 {
        let delay = if milliseconds.is_finite() {
            milliseconds.clamp(0.0, f64::from(constants::MAX_COOLDOWN_MS))
        } else {
            0.0
        };
        if index < self.members {
            let route = self.cooled.entry(index).or_default();
            let deadline = now + delay;
            route.until = if route.until.is_nan() || deadline.is_nan() {
                f64::NAN
            } else {
                route.until.max(deadline)
            };
            route.generation += 1.0;
        }
        delay
    }
}

pub(crate) const DISTINCT_MEMBERS: &str =
    "withFailover members need distinct ids (set `id` for members sharing a provider)";

pub(crate) fn eligibility<E>(result: Result<bool, E>) -> bool {
    result.unwrap_or(false)
}

/// Apply a selected delay after sampling the clock, then notify outside the cooldown lock.
pub(crate) fn transition<E, D>(
    delay: Result<f64, D>,
    now: impl FnOnce() -> Result<f64, E>,
    apply: impl FnOnce(f64, f64) -> f64,
    notify: impl FnOnce(f64),
) -> Result<(), E> {
    let delay = delay.unwrap_or(0.0);
    let applied = apply(now()?, delay);
    notify(applied);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::{FailoverClassification, FailoverRoutes, classify_failure};

    #[test]
    fn default_classification_distinguishes_rejections_from_transient_auth_errors() {
        assert_eq!(classify_failure("AUTH"), FailoverClassification::Authentication);
        assert_eq!(
            classify_failure("PROVIDER_CREDENTIAL_LOCK"),
            FailoverClassification::Transient
        );
        assert_eq!(
            classify_failure("PROVIDER_TOKEN_REQUIRED"),
            FailoverClassification::Authentication
        );
        assert_eq!(
            classify_failure("CONTEXT_WINDOW_EXCEEDED"),
            FailoverClassification::Ineligible
        );
        assert_eq!(classify_failure("RATE_LIMIT"), FailoverClassification::RateLimit);
        assert_eq!(classify_failure("QUOTA"), FailoverClassification::Quota);
    }

    #[test]
    fn ready_members_precede_stably_sorted_cooldowns() {
        let mut routes = FailoverRoutes::new(4);
        routes.trip(0, 10.0, 10.0);
        routes.trip(1, 10.0, 5.0);
        routes.trip(2, 10.0, 5.0);
        assert_eq!(routes.order(10.0), [3, 1, 2, 0]);
        assert_eq!(routes.order(15.0), [1, 2, 3, 0]);
        assert_eq!(routes.order(20.0), [0, 1, 2, 3]);
    }

    #[test]
    fn stale_success_cannot_clear_a_later_longer_cooldown() {
        let mut routes = FailoverRoutes::new(2);
        routes.trip(0, 5.0, 100.0);
        let snapshot = routes.generation(0);
        routes.trip(0, 10.0, 1.0);
        routes.succeed(0, snapshot);
        assert_eq!(routes.order(12.0), [1, 0]);
        routes.succeed(0, routes.generation(0));
        assert_eq!(routes.order(12.0), [0, 1]);
    }

    #[test]
    fn clock_and_observer_values_follow_number_semantics() {
        let mut routes = FailoverRoutes::new(2);
        assert_eq!(routes.trip(0, 1.0, f64::INFINITY), 0.0);
        assert_eq!(routes.trip(0, f64::NAN, 1e9), 86_400_000.0);
        assert!(routes.order(f64::NAN).is_empty());
        assert_eq!(routes.order(2.0), [1]);
    }
}
