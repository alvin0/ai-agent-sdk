//! Drive a segment of model-issued calls through ordered host effects.

use crate::io::{AbortSignal, Host, HostError, bridge};
use crate::scheduling::{ScheduleAction, ScheduleMode, tool_schedule_action};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(tag = "phase", rename_all = "camelCase")]
enum Phase {
    Fill(Segment),
    Commit { count: u32 },
    Schedule(ScheduleInput),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub total: u32,
    pub limit: f64,
    #[serde(default)]
    pub drain_in_rust: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScheduleInput {
    #[serde(flatten)]
    schedule: Schedule,
    #[serde(default)]
    batch_commit: bool,
}

#[derive(Deserialize)]
pub struct Segment {
    index: u32,
    total: u32,
    limit: f64,
}

struct Filled {
    index: u32,
    carried: bool,
    mode: Option<ScheduleMode>,
}

async fn prepare(host: &impl Host, index: u32, signal: &AbortSignal) -> Result<Option<ScheduleMode>, HostError> {
    let mode = host.call("prepare", json!(index), signal).await?;
    if mode.is_null() {
        return Ok(None);
    }
    mode.as_f64()
        .and_then(|mode| ScheduleMode::try_from(mode).ok())
        .map(Some)
        .ok_or_else(|| HostError::Other("invalid tool preparation mode".into()))
}

/// Start parallel bodies in model order without waiting for their results. A
/// host's start effect finishes when authorization and launch are complete.
pub async fn fill<H: Host>(host: &H, signal: &AbortSignal, segment: Segment) -> Result<Value, HostError> {
    let Filled { index, carried, .. } = fill_segment(host, signal, segment).await?;
    Ok(json!({ "index": index, "carried": carried }))
}

async fn fill_segment(host: &impl Host, signal: &AbortSignal, segment: Segment) -> Result<Filled, HostError> {
    let Segment {
        mut index,
        total,
        limit,
    } = segment;
    let mut started = 0;
    while index < total {
        host.call("start", json!(index), signal).await?;
        index += 1;
        started += 1;
        let remaining = f64::from(total - index);
        if tool_schedule_action(ScheduleMode::Unprepared, f64::from(started), remaining, limit)
            != ScheduleAction::Prepare
        {
            break;
        }
        let mode = prepare(host, index, signal).await?;
        if mode.is_none_or(|mode| {
            tool_schedule_action(mode, f64::from(started), remaining, limit) != ScheduleAction::StartParallel
        }) {
            return Ok(Filled {
                index,
                carried: true,
                mode,
            });
        }
    }
    Ok(Filled {
        index,
        carried: false,
        mode: None,
    })
}

#[derive(Default, Serialize)]
struct Summary {
    conclusion: Option<u32>,
    dispatched: u32,
    declined: u32,
}

impl Summary {
    fn record(&mut self, index: u32, value: &Value) {
        if value.get("concludes").is_some_and(|value| value == true) {
            self.conclusion.get_or_insert(index);
        }
        self.dispatched += u32::from(value.get("dispatched").is_some_and(|value| value == true));
        self.declined += u32::from(value.get("declined").is_some_and(|value| value == true));
    }

    fn add_segment(&mut self, start: u32, segment: Self) {
        self.conclusion = self
            .conclusion
            .or_else(|| segment.conclusion.map(|index| start + index));
        self.dispatched += segment.dispatched;
        self.declined += segment.declined;
    }
}

/// Observe every publication in model order, even when an earlier slot fails.
pub async fn commit<H: Host>(host: &H, signal: &AbortSignal, count: u32) -> Result<Value, HostError> {
    commit_segment(host, signal, count).await.map(|summary| json!(summary))
}

async fn commit_segment(host: &impl Host, signal: &AbortSignal, count: u32) -> Result<Summary, HostError> {
    let mut failure = None;
    let mut summary = Summary::default();
    for index in 0..count {
        match host.call("commit", json!(index), signal).await {
            Ok(result) => summary.record(index, &result),
            Err(error) => {
                failure.get_or_insert(error);
            }
        }
    }
    failure.map_or(Ok(summary), Err)
}

async fn finish_segment(host: &impl Host, signal: &AbortSignal, count: u32, batch: bool) -> Result<Summary, HostError> {
    if !batch || count == 0 {
        return commit_segment(host, signal, count).await;
    }
    let output = host.call("commitSegment", json!(count), signal).await?;
    let outcomes = output
        .as_array()
        .filter(|outcomes| u32::try_from(outcomes.len()) == Ok(count))
        .ok_or_else(|| HostError::Other("invalid tool commit batch size".into()))?;
    let mut summary = Summary::default();
    for (index, outcome) in (0..count).zip(outcomes) {
        summary.record(index, outcome);
    }
    Ok(summary)
}

pub async fn schedule(host: &impl Host, signal: &AbortSignal, plan: Schedule) -> Result<Value, HostError> {
    run_schedule(host, signal, plan, false).await
}

async fn run_schedule(
    host: &impl Host,
    signal: &AbortSignal,
    plan: Schedule,
    batch_commit: bool,
) -> Result<Value, HostError> {
    let Schedule {
        total,
        limit,
        drain_in_rust,
    } = plan;
    let mut index = 0;
    let mut pending = None;
    let mut summary = Summary::default();
    while index < total {
        let mode = if let Some(mode) = pending.take() {
            Some(mode)
        } else {
            prepare(host, index, signal).await?
        };
        match mode {
            None => break,
            Some(ScheduleMode::Exclusive) => {
                let result = host.call("exclusive", json!(index), signal).await?;
                summary.record(index, &result);
                index += 1;
            }
            Some(_) => {
                host.call("beginSegment", Value::Null, signal).await?;
                let filled = match fill_segment(host, signal, Segment { index, total, limit }).await {
                    Ok(filled) => filled,
                    Err(error) => {
                        drain(host, drain_in_rust, batch_commit).await?;
                        return Err(error);
                    }
                };
                summary.add_segment(
                    index,
                    finish_segment(host, signal, filled.index - index, batch_commit).await?,
                );
                if filled.carried && filled.mode.is_none() {
                    break;
                }
                pending = filled.mode;
                index = filled.index;
            }
        }
    }
    Ok(json!(summary))
}

async fn drain(host: &impl Host, in_rust: bool, batch_commit: bool) -> Result<(), HostError> {
    let cleanup = AbortSignal::default();
    if !in_rust {
        host.call("drainSegment", Value::Null, &cleanup).await?;
    } else {
        let count = host.call("beginDraining", Value::Null, &cleanup).await?;
        let count = count
            .as_u64()
            .and_then(|value| u32::try_from(value).ok())
            .unwrap_or_default();
        let _ = finish_segment(host, &cleanup, count, batch_commit).await;
    }
    Ok(())
}

pub fn task(input: &str, sync: bridge::SyncEffects) -> serde_json::Result<bridge::BridgeTask> {
    let phase = serde_json::from_str(input)?;
    Ok(bridge::BridgeTask::new(sync, move |host, signal| async move {
        match phase {
            Phase::Fill(segment) => fill(&host, &signal, segment).await,
            Phase::Commit { count } => commit(&host, &signal, count).await,
            Phase::Schedule(plan) => run_schedule(&host, &signal, plan.schedule, plan.batch_commit).await,
        }
        .map_err(bridge::callback_error)
    })
    .with_js_utf16(false))
}

#[cfg(test)]
mod tests {
    use super::{AbortSignal, HostError, finish_segment};
    use crate::io::{executor::block_on, testing::ScriptedHost};
    use serde_json::json;

    #[test]
    fn commit_effect_count_does_not_scale_with_segment_size() -> Result<(), HostError> {
        for count in [1, 8, 64] {
            let host = ScriptedHost::default();
            host.callback_results.borrow_mut().push_back(Ok(json!(
                (0..count)
                    .map(|index| json!({
                        "dispatched": true,
                        "concludes": index == count - 1,
                    }))
                    .collect::<Vec<_>>()
            )));
            let summary = block_on(finish_segment(&host, &AbortSignal::default(), count, true))?;
            assert_eq!(summary.dispatched, count);
            assert_eq!(summary.conclusion, Some(count - 1));
            assert_eq!(&*host.calls.borrow(), &[("commitSegment".into(), json!(count))]);
        }
        Ok(())
    }

    #[test]
    fn rejects_a_commit_batch_with_missing_results() {
        let host = ScriptedHost::default();
        host.callback_results.borrow_mut().push_back(Ok(json!([])));
        let result = block_on(finish_segment(&host, &AbortSignal::default(), 1, true));
        assert!(matches!(result, Err(HostError::Other(message)) if message == "invalid tool commit batch size"));
    }
}
