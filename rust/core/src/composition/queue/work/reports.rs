use super::*;
use crate::composition::{boundary_rank, open_status};

impl Round {
    pub(super) fn status(&self, input: &Value, sealed: bool) -> Option<&'static str> {
        if sealed || flag(input, "closed") {
            return Some("closed");
        }
        if flag(input, "aborted") {
            return Some("aborted");
        }
        (self.timed_out || !self.deadline.is_finite() || number(input, "now") >= self.deadline).then_some("timed-out")
    }
}

impl Worker {
    pub(super) fn report(&mut self, input: &Value) -> ResultOf {
        let round = self.rounds.get(&key(input)?).ok_or(InvalidDeliveryBudget)?;
        let forced = input
            .get("forced")
            .and_then(Value::as_str)
            .or_else(|| round.status(input, self.sealed));
        if forced == Some("timed-out") && !round.background {
            Health::add(&mut self.health.timeouts, 1);
        }
        let required = self
            .exporters
            .iter()
            .enumerate()
            .filter(|(_, row)| row.requirement == "required")
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        let mut items = 0;
        let mut critical = 0;
        for key in round.targets.iter().filter(|key| !round.finished.contains(key)) {
            let pending = self.pending.get(key);
            if pending.is_none_or(|set| !set.is_empty()) {
                items += 1;
            }
            if required.iter().any(|i| pending.is_none_or(|set| set.contains(i))) {
                critical += 1;
            }
        }
        let delivered = forced.is_none() && critical == 0;
        let complete = delivered && items == 0 && !round.incomplete && !round.failed;
        let boundary = self
            .exporters
            .iter()
            .filter(|row| delivered && row.requirement == "required")
            .map(|row| row.boundary.as_str())
            .min_by_key(|b| boundary_rank(Some(b)))
            .unwrap_or("none");
        let status = forced.unwrap_or_else(|| open_status(complete, delivered));
        let paced = !round.failures.is_empty();
        let step = !matches!(status, "timed-out" | "closed") && !paced && !round.step_incomplete;
        Ok(
            json!({"info":{"status":status,"complete":complete,"requiredComplete":delivered,"reachedBoundary":boundary,
            "targetItems":round.targets.len(),"pendingItems":items,"pendingRequired":critical},
            "step":{"complete":step,"progressed":round.progressed,"paced":paced}}),
        )
    }
}

impl Health {
    pub(super) fn add(target: &mut u64, amount: usize) {
        *target = target
            .saturating_add(u64::try_from(amount).unwrap_or(u64::MAX))
            .min(9_007_199_254_740_991);
    }

    pub(super) fn snapshot(&self) -> ResultOf {
        let mut health = json!({"exported":self.exported,"exporterFailures":self.failures,
            "flushTimeouts":self.timeouts,"requiredFailure":self.required_failure});
        if let Some(at) = &self.last {
            health
                .as_object_mut()
                .ok_or(InvalidDeliveryBudget)?
                .insert("lastExportAt".into(), json!(at));
        }
        Ok(health)
    }
}
