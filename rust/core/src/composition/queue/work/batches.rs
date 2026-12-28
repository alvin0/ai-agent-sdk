use super::*;
use crate::delivery::delivery_batch_prefix;

impl Worker {
    pub(super) fn begin(&mut self, entries: &Entries, input: &Value) -> ResultOf {
        let round = self.rounds.get_mut(&key(input)?).ok_or(InvalidDeliveryBudget)?;
        round.deadline = number(input, "deadline");
        if let Some(status) = round.status(input, self.sealed) {
            return Ok(json!({"forced":status}));
        }
        let fresh = round
            .targets
            .iter()
            .filter(|id| !self.pending.contains_key(id))
            .filter_map(|id| entries.entry(*id))
            .collect::<Vec<_>>();
        let mut rows = fresh.as_slice();
        let mut selections = Vec::new();
        while !rows.is_empty() {
            let sizes = rows
                .iter()
                .enumerate()
                .take_while(|(i, _)| u32::try_from(*i).is_ok_and(|n| f64::from(n) < self.limits.max_batch_events))
                .map(|(_, item)| match item.kind {
                    Kind::Event => item.bytes,
                    Kind::RunRecord => -item.bytes,
                })
                .collect::<Vec<_>>();
            let count = delivery_batch_prefix(&sizes, number(input, "envelope"), self.limits.max_batch_bytes);
            let count = usize::try_from(count)
                .ok()
                .filter(|n| *n > 0)
                .ok_or(InvalidDeliveryBudget)?;
            let (batch, rest) = rows.split_at_checked(count).ok_or(InvalidDeliveryBudget)?;
            let keys: Vec<_> = batch.iter().map(|row| row.ordinal).collect();
            let by_kind = |kind| {
                batch
                    .iter()
                    .filter(|row| row.kind == kind)
                    .map(|row| row.ordinal)
                    .collect::<Vec<_>>()
            };
            selections.push(json!({"key":keys.first(),"items":keys,"events":by_kind(Kind::Event),
                "records":by_kind(Kind::RunRecord)}));
            rows = rest;
        }
        Ok(json!({"batches":selections}))
    }

    pub(super) fn assign(&mut self, entries: &Entries, input: &Value) -> ResultOf {
        let ids: Vec<u64> = serde_json::from_value(input.clone()).map_err(|_| InvalidDeliveryBudget)?;
        let items = ids
            .iter()
            .filter_map(|id| entries.entry(*id).cloned())
            .collect::<Vec<_>>();
        for item in &items {
            self.pending.insert(item.ordinal, (0..self.exporters.len()).collect());
        }
        self.tasks.push(Task {
            key: *ids.first().ok_or(InvalidDeliveryBudget)?,
            items,
        });
        Ok(Value::Null)
    }

    pub(super) fn order(&self, input: &Value) -> ResultOf {
        let targets: HashSet<_> = self.round(input)?.targets.iter().collect();
        let relevant = self
            .tasks
            .iter()
            .filter(|task| task.items.iter().any(|entry| targets.contains(&entry.ordinal)));
        Ok(json!(relevant.map(|task| task.key).collect::<Vec<_>>()))
    }

    pub(super) fn settle(&mut self, input: &Value, pressure: bool) -> ResultOf {
        let id = input.get("task").and_then(Value::as_u64).ok_or(InvalidDeliveryBudget)?;
        let rows = input
            .get("report")
            .and_then(|v| v.get("exporters"))
            .and_then(Value::as_array)
            .ok_or(InvalidDeliveryBudget)?;
        for row in rows {
            let index = row
                .get("exporterIndex")
                .and_then(Value::as_u64)
                .and_then(|i| usize::try_from(i).ok())
                .ok_or(InvalidDeliveryBudget)?;
            let terminal = self.outcome(input, row, (index, pressure))?;
            self.ack(id, row, (index, terminal))?;
        }
        let task = self.tasks.iter().find(|t| t.key == id).ok_or(InvalidDeliveryBudget)?;
        let settled = task
            .items
            .iter()
            .filter(|e| self.pending.get(&e.ordinal).is_some_and(BTreeSet::is_empty))
            .map(|e| e.ordinal)
            .collect::<Vec<_>>();
        let complete = input.pointer("/report/complete").is_some_and(|value| value == true);
        if !complete {
            self.rounds
                .get_mut(&key(input)?)
                .ok_or(InvalidDeliveryBudget)?
                .incomplete = true;
        }
        let stamp = complete && !settled.is_empty() && !self.exporters.is_empty();
        if stamp {
            Health::add(&mut self.health.exported, settled.len());
        }
        for active in self.rounds.values_mut() {
            active.finished.extend(
                settled
                    .iter()
                    .copied()
                    .filter(|ordinal| active.targets.contains(ordinal)),
            );
        }
        let retire = settled.len() == task.items.len();
        if retire {
            for ordinal in &settled {
                self.pending.remove(ordinal);
            }
            self.tasks.retain(|t| t.key != id);
        }
        Ok(json!({"settled":settled,"retire":retire,"stamp":stamp}))
    }

    fn ack(&mut self, id: u64, row: &Value, (index, terminal): (usize, bool)) -> ResultOf<()> {
        let task = self.tasks.iter().find(|t| t.key == id).ok_or(InvalidDeliveryBudget)?;
        let accepted = |key| {
            row.get("delivery")
                .and_then(|v| v.get(key))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect::<HashSet<_>>()
        };
        let events = accepted("acceptedEventIds");
        let records = accepted("acceptedRunIds");
        for entry in &task.items {
            let ids = if entry.kind == Kind::Event { &events } else { &records };
            if (terminal || ids.contains(entry.id.as_ref()))
                && let Some(pending) = self.pending.get_mut(&entry.ordinal)
            {
                pending.remove(&index);
            }
            if !terminal {
                continue;
            }
            for round in self.rounds.values_mut() {
                round.failed |= round.targets.contains(&entry.ordinal);
            }
        }
        Ok(())
    }

    fn outcome(&mut self, input: &Value, row: &Value, (index, pressure): (usize, bool)) -> ResultOf<bool> {
        let round = self.rounds.get_mut(&key(input)?).ok_or(InvalidDeliveryBudget)?;
        let delivery = row.get("delivery").ok_or(InvalidDeliveryBudget)?;
        let status = delivery
            .get("status")
            .and_then(Value::as_str)
            .ok_or(InvalidDeliveryBudget)?;
        round.progressed |= matches!(status, "complete" | "partial");
        round.step_incomplete |= !flag(delivery, "complete") && status != "deferred";
        round.timed_out |= status == "timed-out";
        let best = row.get("requirement").and_then(Value::as_str) == Some("best-effort");
        let pause = self.paused.get(&index);
        let tentative = round.background && pause.is_none_or(Pause::tentative);
        let action = scheduler::settlement_action(status, best, round.background, tentative);
        if action & scheduler::INSPECT_DEFERRED != 0 {
            let deferred = round.failures.contains(&index) || pause.is_some_and(|p| p.until > number(input, "now"));
            return Ok(deferred && self.shed(index, pressure));
        }
        if action & scheduler::RESET_BACKOFF != 0 {
            self.paused.remove(&index);
        }
        if action & scheduler::REMEMBER_FAILURE != 0 {
            round.failures.insert(index);
        }
        if action & scheduler::RECORD_FAILURE != 0 {
            Health::add(&mut self.health.failures, 1);
            self.health.required_failure |= !best;
        }
        Ok(action & scheduler::SETTLE_FAILED != 0 || (pressure && action & scheduler::SETTLE_IF_PRESSURED != 0))
    }
}
