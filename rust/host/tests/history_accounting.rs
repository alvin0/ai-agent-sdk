use ai_agent_sdk::{
    TokioHost,
    core::{
        accounting::{
            UsageCounters,
            budget::{project_budget, rollup_budget},
            estimate::estimate,
            rollup::usage_coverage_rollup,
            sum_usage_counters,
        },
        agent_policy,
        history::{replay, storage},
        io::{AbortSignal, HostError, bridge::policy::Fault},
    },
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{error::Error, io};

type TestResult = Result<(), Box<dyn Error>>;

#[test]
fn replays_history_projection_and_restore_limits() -> TestResult {
    let record: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/history/journal.json"))?;
    let entries = record
        .pointer("/snapshot/entries")
        .and_then(Value::as_array)
        .ok_or_else(|| io::Error::other("missing journal entries"))?;
    let mut effects = Vec::new();
    let input = json!({ "object": true, "maxEntries": 5 });
    let restored = agent_policy::dispatch("historyRestore", &input, &mut |effect, _| {
        effects.push(effect.to_owned());
        match effect {
            "version" => Ok(record.pointer("/snapshot/version").cloned().unwrap_or_default()),
            "entries" => Ok(json!(entries.len())),
            _ => Err(Fault::new("Error", "unexpected history effect")),
        }
    });
    assert_eq!(restored.ok(), Some(Value::Null));
    assert_eq!(effects, ["version", "entries"]);
    let rows: Vec<_> = entries
        .iter()
        .map(|entry| {
            json!({
                "seq": entry.get("seq"),
                "message": true,
                "replacement": entry.get("surfaceOp").filter(|op| op.is_object()),
            })
        })
        .map(serde_json::from_value)
        .collect::<Result<_, _>>()?;
    let seqs: Vec<_> = replay::project(&rows)
        .iter()
        .filter_map(|&index| entries.get(index).and_then(|entry| entry.get("seq")))
        .collect();
    assert_eq!(json!(seqs), record.get("surface").cloned().unwrap_or_default());
    let sizes: Vec<_> = entries
        .iter()
        .map(|entry| u32::try_from(entry.to_string().len()).map(f64::from))
        .collect::<Result<_, _>>()?;
    let size: f64 = sizes.iter().sum();
    assert_eq!(storage::check_bytes(&sizes, 0.0, size, size), [0.0, size]);
    assert_eq!(storage::check_bytes(&sizes, 0.0, size, size - 1.0), [2.0, size]);
    Ok(())
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Counters {
    input_tokens: Option<f64>,
    output_tokens: Option<f64>,
    total_tokens: Option<f64>,
    cache_read_tokens: Option<f64>,
    cache_write_tokens: Option<f64>,
    reasoning_tokens: Option<f64>,
}

impl From<Counters> for UsageCounters {
    fn from(counters: Counters) -> Self {
        Self {
            input_tokens: counters.input_tokens,
            output_tokens: counters.output_tokens,
            total_tokens: counters.total_tokens,
            cache_read_tokens: counters.cache_read_tokens,
            cache_write_tokens: counters.cache_write_tokens,
            reasoning_tokens: counters.reasoning_tokens,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    reported: Counters,
    estimated: Option<Counters>,
    coverage: String,
    #[serde(default)]
    authoritative: bool,
    #[serde(default)]
    possibly_billed_attempts_without_usage: f64,
    #[serde(default)]
    dispatch_state: String,
    #[serde(default)]
    attempts: Vec<Report>,
}

impl Report {
    fn budget(&self, authoritative: bool) -> Option<f64> {
        let direct = self.reported;
        let estimate = if authoritative {
            Counters::default()
        } else {
            self.estimated.unwrap_or_default()
        };
        let total = direct.total_tokens.or(estimate.total_tokens);
        if authoritative && direct.total_tokens.is_some() {
            return total;
        }
        let parts: Vec<_> = [
            direct.input_tokens.or(estimate.input_tokens),
            direct.cache_read_tokens.or(estimate.cache_read_tokens),
            direct.cache_write_tokens.or(estimate.cache_write_tokens),
            direct.output_tokens.or(estimate.output_tokens),
        ]
        .into_iter()
        .flatten()
        .collect();
        if parts.is_empty() {
            total
        } else {
            Some(project_budget(&parts, total.unwrap_or(0.0)))
        }
    }
}

#[derive(Deserialize)]
struct UsageRecord {
    reports: Vec<Report>,
    result: Value,
    errors: Vec<Value>,
}

#[test]
fn replays_rollup_budgets_and_provider_evidence() -> TestResult {
    let cases: Vec<UsageRecord> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/accounting/usage.json"))?;
    for case in cases {
        let mut budget = Vec::new();
        let mut coverage = Vec::new();
        for call in &case.reports {
            let kind = match call.coverage.as_str() {
                "missing" => 0.0,
                "partial" => 1.0,
                "complete" => 2.0,
                "not-applicable" => 3.0,
                _ => 4.0,
            };
            coverage.extend([
                f64::from(u32::try_from(call.attempts.len())?),
                kind,
                call.possibly_billed_attempts_without_usage,
            ]);
            let sent: Vec<_> = call
                .attempts
                .iter()
                .filter(|attempt| attempt.dispatch_state != "not-sent")
                .collect();
            let logical = call.budget(call.authoritative);
            budget.extend([
                f64::from(u8::from(logical.is_some())),
                logical.unwrap_or(0.0),
                f64::from(u32::try_from(sent.len())?),
            ]);
            for attempt in sent {
                let tokens = attempt.budget(attempt.coverage == "complete");
                budget.extend([f64::from(u8::from(tokens.is_some())), tokens.unwrap_or(0.0)]);
            }
        }
        let result = rollup_budget(&budget);
        let (tokens, diagnostics) = result
            .split_first()
            .ok_or_else(|| io::Error::other("missing budget rollup"))?;
        let expected = case.result.get("budgetTokens").and_then(Value::as_f64);
        assert_eq!((*tokens != f64::NEG_INFINITY).then_some(*tokens), expected);
        let counters = sum_usage_counters(case.reports.iter().map(|report| report.reported.into()))
            .map_err(|_| io::Error::other("invalid fixture usage"))?;
        assert_eq!(case.errors.len(), diagnostics.len() + usize::from(counters.overflow));
        check_coverage(&case.result, &coverage);
    }
    Ok(())
}

fn check_coverage(result: &Value, coverage: &[f64]) {
    let [attempts, complete, partial, estimated, missing, not_applicable, billed] = usage_coverage_rollup(coverage);
    for (name, count) in [
        ("attempts", attempts),
        ("complete", complete),
        ("partial", partial),
        ("estimated", estimated),
        ("missing", missing),
        ("notApplicable", not_applicable),
        ("possiblyBilledAttemptsWithoutUsage", billed),
    ] {
        assert_eq!(
            result
                .get("coverage")
                .and_then(|coverage| coverage.get(name))
                .and_then(Value::as_f64),
            Some(count)
        );
    }
}

#[tokio::test(flavor = "current_thread")]
async fn estimator_callbacks_preserve_host_errors() -> TestResult {
    let marker = json!({ "opaque": "estimator error" });
    let raised = marker.clone();
    let host = TokioHost::new()?.with_callback("estimateUsage", async move |_, _| {
        Err(HostError::Callback(raised.clone()))
    });
    let signal = AbortSignal::default();
    assert_eq!(
        estimate(&host, Value::Null, 1000, &signal).await,
        Err(HostError::Callback(marker))
    );
    Ok(())
}
