use crate::{
    accounting::{UsageCounters as Counters, UsageValidation, sum_usage_counters},
    model::UsageCounters,
};
use serde_json::Value;

#[derive(Clone, Debug)]
pub(super) struct UsageEvidence {
    pub(super) reported: UsageCounters,
    pub(super) authoritative: bool,
    pub(super) overflow: bool,
    /// No call of a model stands behind it.
    pub(super) idle: bool,
}

#[derive(Default)]
pub(super) struct Usage {
    calls: Vec<Counters>,
    authoritative: Option<bool>,
}

impl Usage {
    /// Record what a stream said about its call. The exact total follows from the
    /// separate counters when the provider gives none.
    pub(super) fn add(&mut self, raw: Option<&UsageCounters>) -> UsageEvidence {
        let evidence = raw.map_or_else(UsageValidation::default, provider);
        self.push(evidence.counters, evidence.complete)
    }

    /// A call that sent nothing has an exact report without usage.
    pub(super) fn record(&mut self, raw: Option<&UsageCounters>, authoritative: bool) -> UsageEvidence {
        let evidence = raw.map_or_else(UsageValidation::default, validate);
        let unsent = evidence.counters == Counters::default();
        self.push(evidence.counters, authoritative && (evidence.complete || unsent))
    }

    fn push(&mut self, counters: Counters, authoritative: bool) -> UsageEvidence {
        self.authoritative = Some(self.authoritative.unwrap_or(true) && authoritative);
        self.calls.push(counters);
        UsageEvidence {
            reported: projected(counters),
            overflow: false,
            authoritative,
            idle: false,
        }
    }

    pub(super) fn finish(&self) -> UsageEvidence {
        if self.calls.is_empty() {
            return UsageEvidence {
                reported: projected(Counters {
                    input_tokens: Some(0.0),
                    output_tokens: Some(0.0),
                    total_tokens: Some(0.0),
                    ..Counters::default()
                }),
                authoritative: true,
                idle: true,
                overflow: false,
            };
        }
        match sum_usage_counters(self.calls.iter().copied()) {
            Ok(sum) => UsageEvidence {
                reported: projected(sum.counters),
                overflow: sum.overflow,
                authoritative: self.authoritative.unwrap_or(false) && !sum.overflow,
                idle: false,
            },
            Err(error) => UsageEvidence {
                reported: projected(error.counters),
                overflow: error.overflow,
                authoritative: false,
                idle: false,
            },
        }
    }
}

/// The code of the error in what a provider said about its use.
pub(super) fn fault(raw: &UsageCounters) -> Option<&'static str> {
    validation_fault(&provider(raw))
}

/// The same diagnostic applies to the logical call and the credited attempt.
pub(super) fn validation_fault(seen: &UsageValidation) -> Option<&'static str> {
    if seen.overflow {
        Some("USAGE_COUNTER_OVERFLOW")
    } else {
        (seen.invalid_fields | seen.invalid_relationships != 0).then_some("USAGE_INVALID")
    }
}

pub(super) fn provider(raw: &UsageCounters) -> UsageValidation {
    read(raw).validate(true)
}

pub(super) fn validate(raw: &UsageCounters) -> UsageValidation {
    read(raw).validate(false)
}

pub(super) fn read(raw: &UsageCounters) -> Counters {
    let number = |value: &Option<Value>| value.as_ref().map(|value| value.as_f64().unwrap_or(f64::NAN));
    Counters {
        input_tokens: number(&raw.input_tokens),
        output_tokens: number(&raw.output_tokens),
        total_tokens: number(&raw.total_tokens),
        cache_read_tokens: number(&raw.cache_read_tokens),
        cache_write_tokens: number(&raw.cache_write_tokens),
        reasoning_tokens: number(&raw.reasoning_tokens),
    }
}

pub(super) fn projected(counters: Counters) -> UsageCounters {
    let field = |value: Option<f64>| value.and_then(serde_json::Number::from_f64).map(Value::Number);
    UsageCounters {
        input_tokens: field(counters.input_tokens),
        output_tokens: field(counters.output_tokens),
        total_tokens: field(counters.total_tokens),
        cache_read_tokens: field(counters.cache_read_tokens),
        cache_write_tokens: field(counters.cache_write_tokens),
        reasoning_tokens: field(counters.reasoning_tokens),
        ..UsageCounters::default()
    }
}

#[cfg(test)]
mod tests {
    use super::Usage;
    use crate::model::UsageCounters;
    use serde_json::json;

    #[test]
    fn derives_totals_and_preserves_disjoint_cache_usage() -> serde_json::Result<()> {
        let raw: UsageCounters = serde_json::from_value(json!({
            "inputTokens": 140, "outputTokens": 20, "cacheReadTokens": 20, "reasoningTokens": 10
        }))?;
        let mut usage = Usage::default();
        let first = usage.add(Some(&raw));
        assert!(first.authoritative);
        assert_eq!(first.reported.total_tokens, Some(json!(180.0)));
        usage.add(Some(&raw));
        let total = usage.finish();
        assert!(total.authoritative);
        assert_eq!(
            total.reported.input_tokens.and_then(|value| value.as_f64()),
            Some(280.0)
        );
        assert_eq!(
            total.reported.cache_read_tokens.and_then(|value| value.as_f64()),
            Some(40.0)
        );
        assert_eq!(total.reported.total_tokens, Some(json!(360.0)));
        Ok(())
    }
}
