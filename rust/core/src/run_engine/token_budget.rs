//! Fold a logical model call's evidence once before admitting the next effect.
use super::{
    Fault,
    report::{Coverage, ModelRecord},
};
use crate::accounting::{fold_usage_budget, is_safe_integer};
use serde::Deserialize;

const MISSING: f64 = f64::NEG_INFINITY;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Stop {
    Exhausted,
    Unavailable { model_call_id: String },
}

#[derive(Clone, Copy, Deserialize)]
#[serde(try_from = "f64")]
pub(super) struct Limit(f64);

impl TryFrom<f64> for Limit {
    type Error = Fault;

    fn try_from(maximum: f64) -> Result<Self, Fault> {
        if !is_safe_integer(maximum) || maximum < 1.0 {
            return Err(Fault::InvalidConfig);
        }
        Ok(Self(maximum))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum MissingUsage {
    Stop,
    CountKnown,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(try_from = "f64")]
pub(super) struct Reserve(f64);

impl TryFrom<f64> for Reserve {
    type Error = Fault;

    fn try_from(value: f64) -> Result<Self, Fault> {
        if !is_safe_integer(value) || value < 0.0 {
            return Err(Fault::InvalidConfig);
        }
        Ok(Self(value))
    }
}

impl Reserve {
    pub(super) fn valid_for(self, maximum: Option<Limit>) -> bool {
        maximum.is_none_or(|maximum| self.0 < maximum.0)
    }
}

/// What the tokens that are left do not cover.
#[derive(Clone, Copy, Default)]
pub(super) struct Shortage {
    /// The reserve that the final report needs.
    pub(super) report: bool,
    /// Another request as costly as the costliest one so far.
    pub(super) next_request: bool,
}

/// The largest settled charge predicts the cost of another request.
#[derive(Default)]
pub(crate) struct PeakCharge(f64);

impl PeakCharge {
    pub(crate) fn record(&mut self, tokens: Option<f64>) {
        if let Some(amount) = tokens {
            self.0 = if self.0.is_nan() || amount.is_nan() {
                f64::NAN
            } else {
                self.0.max(amount)
            };
        }
    }

    pub(crate) fn tokens(&self) -> f64 {
        self.0
    }

    /// Leave room for up to two more requests, subject to the caller's explicit floor.
    pub(crate) fn reserve(&self, configured: f64, total: f64) -> f64 {
        if configured.is_nan() || self.0.is_nan() || total.is_nan() {
            return f64::NAN;
        }
        configured.max((2.0 * self.0).min((total / 2.0).floor()))
    }
}

pub(super) struct TokenBudget {
    maximum: Limit,
    policy: MissingUsage,
    total: f64,
    stopped: Option<Stop>,
    reminded: f64,
    reserve: Option<Reserve>,
    costliest: PeakCharge,
    stream: Option<String>,
}

impl TokenBudget {
    pub(super) fn new(maximum: Limit, policy: MissingUsage) -> Self {
        Self {
            maximum,
            policy,
            total: MISSING,
            stopped: None,
            reminded: 0.0,
            reserve: None,
            costliest: PeakCharge::default(),
            stream: None,
        }
    }

    pub(super) fn with_reserve(mut self, reserve: Option<Reserve>) -> Self {
        self.reserve = reserve.filter(|reserve| reserve.0 > 0.0);
        self
    }

    pub(super) fn shortage(&self) -> Shortage {
        Shortage {
            report: self.reserve_reached(),
            next_request: self.total > MISSING && self.total + self.costliest.tokens() > self.maximum.0,
        }
    }

    fn reserve_reached(&self) -> bool {
        self.stopped.is_none()
            && self.reserve.is_some_and(|configured| {
                let reserve = self.costliest.reserve(configured.0, self.maximum.0);
                self.total >= self.maximum.0 - reserve
            })
    }

    /// A direct stream has no separate provider report. Charge its validated evidence once at EOF.
    pub(super) fn begin_charge(&mut self, call: &str) {
        self.stream = Some(call.to_owned());
    }

    pub(super) fn record(&mut self, report: &ModelRecord) -> Option<Stop> {
        let budget = super::report::call_budget(report);
        let missing = (self.policy == MissingUsage::Stop)
            .then(|| unavailable(report))
            .flatten();
        self.add(budget, missing);
        self.stopped.clone()
    }

    pub(super) fn reminder(&mut self) -> Option<String> {
        if self.stopped.is_some() {
            return None;
        }
        let cursor = crate::execution::reminders::token_reminder_cursor(self.maximum.0, self.total, self.reminded);
        if cursor == 0.0 {
            return None;
        }
        self.reminded = cursor;
        Some(crate::execution::reminders::token_notice(
            self.maximum.0,
            self.total,
            cursor,
        ))
    }

    pub(super) fn record_summary(&mut self, report: &ModelRecord) -> Option<Stop> {
        self.add(None, unavailable(report));
        self.stopped.clone()
    }

    fn add(&mut self, budget: Option<f64>, unavailable: Option<&str>) {
        if let Some(tokens) = budget {
            self.costliest.record(Some(tokens));
            self.total = fold_usage_budget(self.total.max(0.0), MISSING, tokens);
        }
        if self.stopped.is_none() {
            self.stopped = if let Some(model_call_id) = unavailable {
                Some(Stop::Unavailable {
                    model_call_id: model_call_id.to_owned(),
                })
            } else if self.total >= self.maximum.0 {
                Some(Stop::Exhausted)
            } else {
                None
            };
        }
    }
}

pub(super) fn unavailable(report: &ModelRecord) -> Option<&str> {
    (report.estimated.is_none()
        && matches!(report.coverage, Coverage::Missing | Coverage::Partial)
        && report.possibly_billed_attempts_without_usage > 0)
        .then_some(report.model_call_id.as_str())
}

impl super::AgentRun {
    pub(super) fn charge_budget(&mut self, charge: impl FnOnce(&mut TokenBudget) -> Option<Stop>) {
        if let Some(budget) = &mut self.budget.tokens {
            self.token_stop = charge(budget);
            self.shortage = budget.shortage();
            if let Some(reminder) = budget.reminder() {
                self.pending_token_reminder = Some(reminder);
            }
        }
    }

    pub(super) fn charge_stream(
        &mut self,
        evidence: &super::usage::UsageEvidence,
        attempts: Option<&super::report::transport::Settlement>,
    ) {
        let Some(id) = self.budget.tokens.as_mut().and_then(|budget| budget.stream.take()) else {
            return;
        };
        self.charge_budget(|budget| {
            let missing =
                budget.policy == MissingUsage::Stop && attempts.map_or(!evidence.authoritative, |rows| rows.missing());
            let logical = crate::accounting::budget::tokens(
                super::usage::read(&evidence.reported),
                None,
                evidence.authoritative,
                None,
            );
            let tokens = attempts.map_or(logical, |rows| rows.budget(logical));
            budget.add(tokens, missing.then_some(&id));
            budget.stopped.clone()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Fault, Limit, MISSING, MissingUsage, Reserve, Stop, TokenBudget};

    #[test]
    fn report_reserve_uses_the_costliest_request_and_hard_exhaustion_wins() -> Result<(), Fault> {
        let maximum = Limit::try_from(40.0)?;
        let reserve = Reserve::try_from(2.0)?;
        let mut budget = TokenBudget::new(maximum, MissingUsage::Stop).with_reserve(Some(reserve));
        budget.add(Some(16.0), None);
        assert!(!budget.reserve_reached());
        budget.add(Some(4.0), None);
        assert!(budget.reserve_reached());
        budget.add(Some(20.0), None);
        assert_eq!(budget.stopped, Some(Stop::Exhausted));
        assert!(!budget.reserve_reached());
        Ok(())
    }

    #[test]
    fn accumulated_usage_exhausts_at_the_exact_limit_and_never_unlatches() -> Result<(), Fault> {
        for used in [0.0, 1.0, 5.0, 33.0, 99.0] {
            let mut state = TokenBudget::new(Limit::try_from(100.0)?, MissingUsage::Stop);
            state.add(None, None);
            assert_eq!(state.total, MISSING);
            state.add(Some(used), None);
            assert!(state.stopped.is_none());
            state.add(Some(100.0 - used), None);
            assert_eq!(state.total, 100.0);
            assert_eq!(state.stopped, Some(Stop::Exhausted));
            state.add(None, Some("unavailable"));
            assert_eq!(state.stopped, Some(Stop::Exhausted));
        }
        Ok(())
    }

    #[test]
    fn emits_each_budget_threshold_on_the_following_request() -> Result<(), Fault> {
        let mut state = TokenBudget::new(Limit::try_from(40.0)?, MissingUsage::CountKnown);
        state.add(Some(12.0), None);
        assert!(state.reminder().is_none());
        state.add(Some(12.0), None);
        let first = state.reminder().ok_or(Fault::InvalidConfig)?;
        assert!(first.starts_with("Token budget: 16 of 40 aggregate tokens remain."));
        assert!(first.contains("Prioritize outstanding verification and reporting."));
        assert!(state.reminder().is_none());
        state.add(Some(6.0), None);
        let later = state.reminder().ok_or(Fault::InvalidConfig)?;
        assert!(later.starts_with("Token budget: 10 of 40 aggregate tokens remain."));
        assert!(later.contains("Stop broad exploration."));
        state.add(Some(10.0), None);
        assert!(state.reminder().is_none());
        Ok(())
    }

    #[test]
    fn unavailable_evidence_fences_the_following_request_even_below_the_limit() -> Result<(), Fault> {
        let mut state = TokenBudget::new(Limit::try_from(100.0)?, MissingUsage::Stop);
        state.add(Some(10.0), None);
        state.add(None, Some("model-call-2"));
        state.add(Some(20.0), None);
        assert_eq!(state.total, 30.0);
        assert_eq!(
            state.stopped,
            Some(Stop::Unavailable {
                model_call_id: "model-call-2".into()
            })
        );
        Ok(())
    }
}
