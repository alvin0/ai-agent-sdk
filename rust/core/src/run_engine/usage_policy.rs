//! Keep provider usage evidence and reconcile only explicitly supported estimate counters.
use super::report::{Coverage, ModelRecord};
use crate::{accounting::policy::UsageDiagnostic, model::UsageCounters};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Mode {
    #[default]
    Warn,
    Fail,
    Estimate,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Config {
    #[serde(default)]
    mode: Mode,
    milliseconds: Option<u32>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Action {
    Preserve,
    Require,
    Estimate { milliseconds: u32 },
}

impl Config {
    pub(super) fn new(mode: Mode, milliseconds: Option<u32>) -> Self {
        Self { mode, milliseconds }
    }

    pub(super) fn action(&self, report: &ModelRecord) -> Action {
        if matches!(report.coverage, Coverage::Complete | Coverage::NotApplicable) {
            return Action::Preserve;
        }
        match self.mode {
            Mode::Warn => Action::Preserve,
            Mode::Fail => Action::Require,
            Mode::Estimate => Action::Estimate {
                milliseconds: self.milliseconds.unwrap_or(30_000),
            },
        }
    }

    pub(super) fn validate(&self) -> bool {
        self.milliseconds.is_none_or(|ms| (1..=2_147_483_647).contains(&ms))
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub(super) enum Estimate {
    Counters { counters: Box<UsageCounters> },
    Failed,
    Cancelled { message: String, code: Option<String> },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum InvalidEstimate {
    Callback,
    InvalidCounters,
    Unchanged,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Requirement {
    #[serde(rename = "type")]
    kind: &'static str,
    code: &'static str,
    message: &'static str,
}

impl Requirement {
    pub(super) fn failed(estimate: Option<InvalidEstimate>) -> Self {
        let diagnostic = UsageDiagnostic::Required;
        Self {
            kind: "AgentSdkError",
            code: diagnostic.code(),
            message: estimate.map_or_else(
                || diagnostic.message(),
                |_| "usage estimation failed after a provider response",
            ),
        }
    }
}

pub(super) fn apply(report: &mut ModelRecord, estimate: Estimate) -> Result<UsageCounters, InvalidEstimate> {
    let Estimate::Counters { counters } = estimate else {
        return Err(InvalidEstimate::Callback);
    };
    let estimated = reconcile(&report.reported, *counters)?;
    let provider_has_counters =
        super::usage::validate(&report.reported).counters != crate::accounting::UsageCounters::default();
    report.coverage = if provider_has_counters {
        Coverage::Partial
    } else {
        Coverage::Estimated
    };
    report.authoritative = false;
    Ok(estimated)
}

fn reconcile(reported: &UsageCounters, mut estimate: UsageCounters) -> Result<UsageCounters, InvalidEstimate> {
    let validation = super::usage::validate(&estimate);
    if validation.invalid_fields != 0 || validation.invalid_relationships != 0 || validation.overflow {
        return Err(InvalidEstimate::InvalidCounters);
    }
    for (field, reported) in [
        (&mut estimate.input_tokens, &reported.input_tokens),
        (&mut estimate.output_tokens, &reported.output_tokens),
        (&mut estimate.total_tokens, &reported.total_tokens),
        (&mut estimate.cache_read_tokens, &reported.cache_read_tokens),
        (&mut estimate.cache_write_tokens, &reported.cache_write_tokens),
        (&mut estimate.reasoning_tokens, &reported.reasoning_tokens),
    ] {
        if reported.is_some() {
            *field = None;
        }
    }
    let validation = super::usage::validate(&estimate);
    if validation.counters == crate::accounting::UsageCounters::default() {
        return Err(InvalidEstimate::Unchanged);
    }
    Ok(super::usage::projected(validation.counters))
}

#[cfg(test)]
mod tests {
    use super::{InvalidEstimate, reconcile};
    use crate::model::UsageCounters;
    use serde_json::json;

    #[test]
    fn an_estimate_cannot_replace_provider_usage() -> Result<(), Box<dyn std::error::Error>> {
        let reported = serde_json::from_value::<UsageCounters>(json!({
            "inputTokens": 12, "totalTokens": 14,
        }))?;
        let attempted = serde_json::from_value::<UsageCounters>(json!({
            "inputTokens": 6, "outputTokens": 4, "totalTokens": 10,
        }))?;
        let projected = reconcile(&reported, attempted).map_err(|_| "invalid estimate")?;
        assert_eq!(
            projected.output_tokens.as_ref().and_then(serde_json::Value::as_f64),
            Some(4.0)
        );
        assert_eq!(projected.input_tokens, None);
        assert_eq!(projected.total_tokens, None);
        let attempted = serde_json::from_value::<UsageCounters>(json!({ "inputTokens": 12 }))?;
        assert!(matches!(
            reconcile(&reported, attempted),
            Err(InvalidEstimate::Unchanged)
        ));
        let attempted = serde_json::from_value::<UsageCounters>(json!({ "inputTokens": -2, "outputTokens": 12 }))?;
        assert!(matches!(
            reconcile(&reported, attempted),
            Err(InvalidEstimate::InvalidCounters)
        ));
        Ok(())
    }
}
