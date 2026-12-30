//! Accumulate work time from sampled host capability transitions.
use crate::run_engine::{Fault, SlotId};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Work {
    Tool,
    Person,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Change {
    Start { slot: SlotId, work: Work, at: f64 },
    End { slot: SlotId, at: f64 },
}

#[derive(Clone, Copy, Deserialize)]
#[serde(try_from = "u64")]
pub(super) struct Limit(f64);

impl TryFrom<u64> for Limit {
    type Error = &'static str;

    fn try_from(value: u64) -> Result<Self, Self::Error> {
        if !(1..=9_007_199_254_740_991).contains(&value) {
            return Err("maxTurnDurationMs must be a positive safe integer");
        }
        serde_json::Number::from(value)
            .as_f64()
            .map(Self)
            .ok_or("invalid work budget")
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Sample {
    pub(super) at: f64,
    #[serde(default)]
    changes: Vec<Change>,
}

impl Sample {
    pub(super) fn at(at: f64) -> Self {
        Self {
            at,
            changes: Vec::new(),
        }
    }

    pub(super) fn prepend(&mut self, mut prior: Self) {
        prior.changes.append(&mut self.changes);
        self.changes = prior.changes;
    }
}

#[derive(Clone)]
pub(super) struct Clock {
    limit: Limit,
    expired: bool,
    started: f64,
    excluded: f64,
    waiting_since: Option<f64>,
    ordinary: usize,
    active: BTreeMap<SlotId, Work>,
}

impl Clock {
    pub(super) fn new(started: f64, limit: Limit) -> Result<Self, Fault> {
        check_stamp(started)?;
        Ok(Self {
            limit,
            expired: false,
            started,
            excluded: 0.0,
            waiting_since: None,
            ordinary: 0,
            active: BTreeMap::new(),
        })
    }

    pub(super) fn accept(&mut self, sample: Sample) -> Result<(), Fault> {
        check_stamp(sample.at)?;
        self.apply(sample.changes)?;
        self.expired = self.spent(sample.at)? >= self.limit.0;
        Ok(())
    }

    pub(super) const fn expired(&self) -> bool {
        self.expired
    }

    pub(super) fn apply(&mut self, changes: Vec<Change>) -> Result<(), Fault> {
        if changes.is_empty() {
            return Ok(());
        }
        let mut next = self.clone();
        next.advance(changes)?;
        *self = next;
        Ok(())
    }

    fn advance(&mut self, changes: Vec<Change>) -> Result<(), Fault> {
        for change in changes {
            let at = match change {
                Change::Start { slot, work, at } => {
                    self.start(slot, work, at)?;
                    at
                }
                Change::End { slot, at } => {
                    check_stamp(at)?;
                    let work = self.active.remove(&slot).ok_or(Fault::CompletionOrder)?;
                    self.ordinary -= usize::from(matches!(work, Work::Tool));
                    at
                }
            };
            if let Some(since) = self.waiting_since.take() {
                self.excluded += at - since;
            }
            if self.ordinary == 0 && !self.active.is_empty() {
                self.waiting_since = Some(at);
            }
        }
        Ok(())
    }

    fn start(&mut self, slot: SlotId, work: Work, at: f64) -> Result<(), Fault> {
        use std::collections::btree_map::Entry;
        check_stamp(at)?;
        let Entry::Vacant(opening) = self.active.entry(slot) else {
            return Err(Fault::CompletionOrder);
        };
        opening.insert(work);
        self.ordinary += usize::from(matches!(work, Work::Tool));
        Ok(())
    }

    pub(super) fn spent(&self, at: f64) -> Result<f64, Fault> {
        check_stamp(at)?;
        let current_wait = self.waiting_since.map_or(0.0, |since| at - since);
        Ok(at - self.started - self.excluded - current_wait)
    }
}

fn check_stamp(at: f64) -> Result<(), Fault> {
    if !at.is_finite() || at.abs() > 8_640_000_000_000_000.0 {
        return Err(Fault::CompletionKind);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Change, Clock, Limit, Sample};

    #[test]
    fn a_wait_only_interval_stops_charging_even_after_ordinary_work_started() -> Result<(), Box<dyn std::error::Error>>
    {
        let mut clock = Clock::new(0.0, Limit(100.0))?;
        let changes: Vec<Change> = serde_json::from_str(
            r#"[
          {"kind":"start","slot":1,"work":"person","at":10},
          {"kind":"start","slot":2,"work":"tool","at":20},
          {"kind":"end","slot":2,"at":50}
        ]"#,
        )?;
        clock.apply(changes)?;
        assert!((clock.spent(100.0)? - 40.0).abs() < f64::EPSILON);
        clock.apply(serde_json::from_str(r#"[{"kind":"end","slot":1,"at":110}]"#)?)?;
        assert!((clock.spent(115.0)? - 45.0).abs() < f64::EPSILON);
        Ok(())
    }

    #[test]
    fn the_work_budget_ignores_time_spent_alone_waiting() -> Result<(), Box<dyn std::error::Error>> {
        let mut clock = Clock::new(0.0, Limit(20.0))?;
        let changes = serde_json::from_str(
            r#"[
            {"kind":"start","slot":1,"work":"person","at":10},
            {"kind":"end","slot":1,"at":200}
        ]"#,
        )?;
        clock.accept(Sample { at: 209.0, changes })?;
        assert!(!clock.expired());
        clock.accept(Sample {
            at: 210.0,
            changes: vec![],
        })?;
        assert!(clock.expired());
        Ok(())
    }

    #[test]
    fn a_receipt_cannot_finish_a_slot_twice() -> Result<(), Box<dyn std::error::Error>> {
        let mut clock = Clock::new(0.0, Limit(100.0))?;
        let changes = serde_json::from_str(
            r#"[
          {"kind":"start","slot":1,"work":"tool","at":1},
          {"kind":"end","slot":1,"at":2},
          {"kind":"end","slot":1,"at":3}
        ]"#,
        )?;
        assert!(clock.apply(changes).is_err());
        assert!(clock.active.is_empty());
        assert!((clock.spent(10.0)? - 10.0).abs() < f64::EPSILON);
        Ok(())
    }
}
