use super::{Outcome, Pipeline, bus, field, invalid};
use crate::{
    io::bridge::policy::Fault,
    leaf::constants::{DRAIN_BACKGROUND_ATTEMPTS, DRAIN_BATCHES_PER_STEP, DRAIN_SHED_PRESSURE},
};
use serde_json::{Value, json};

pub(super) use crate::delivery::pacing::Pause;

fn rows(input: &Value) -> Result<&[Value], Fault> {
    input.as_array().map(Vec::as_slice).ok_or_else(invalid)
}

fn now(input: &Value) -> Result<f64, Fault> {
    field(input, "now").as_f64().ok_or_else(invalid)
}

impl Pipeline {
    pub(super) fn delivery(&mut self, command: &str, input: Value) -> Outcome {
        match command {
            "ids" => self.queue.dispatch("ids", &Value::Null),
            "pressure" => self.queue.dispatch("holds", &json!(DRAIN_SHED_PRESSURE)),
            "backlog" | "step" => self.work(command, &input),
            "wake" => self.wake(&input),
            "pause" => self.pause(&input),
            "pacing" => self.pacing(&input),
            "select" => self.queue.dispatch("batch", &input),
            "batch" => self.batch(&input),
            "ack" | "settle" | "shed" => self.complete(command, &input),
            "accepted" => Ok(json!(super::super::flush::accepted(field(&input, "batch"), &input))),
            "failurePlan" => Ok(failure_plan(&input)),
            "shutdownOrder" => shutdown_order(&input),
            "shutdownFailure" => {
                let mut result = input;
                super::super::shutdown::fail(&mut result);
                Ok(result)
            }
            "outcome" => self.outcome(input),
            "before" => Ok(field(&self.counters, "exported").clone()),
            _ => Err(invalid()),
        }
    }

    fn complete(&mut self, operation: &str, input: &Value) -> Outcome {
        let exporter = field(input, "id");
        let acknowledged = operation == "ack";
        if acknowledged {
            self.paused.remove(exporter.as_str().ok_or_else(invalid)?);
            self.set("lastExportAt", field(input, "at").clone())?;
        }
        let keys = if operation == "shed" {
            self.queue
                .dispatch("target", &json!([input.get("targets"), exporter]))?
        } else {
            field(input, "keys").clone()
        };
        let mut retired = Vec::new();
        for key in rows(&keys)? {
            if self.queue.dispatch("settle", &json!([key, exporter]))? != true
                || self.queue.dispatch("delete", key)? != true
            {
                continue;
            }
            if acknowledged {
                self.increment("exported")?;
            }
            self.records.remove(&key.as_u64().ok_or_else(invalid)?);
            retired.push(key);
        }
        Ok(json!(retired))
    }

    pub(super) fn ready(&mut self, ids: &Value, force: bool) -> Result<bool, Fault> {
        for id in rows(ids)? {
            let backlog = self.queue.dispatch("backlog", id)?;
            let events = field(&backlog, "events").as_f64().ok_or_else(invalid)?;
            let bytes = field(&backlog, "bytes").as_f64().ok_or_else(invalid)?;
            if (force && events > 0.) || events >= self.max_events || bytes >= self.max_bytes {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn work(&mut self, command: &str, input: &Value) -> Outcome {
        let now = now(input)?;
        let pressure = self.queue.dispatch("holds", &json!(DRAIN_SHED_PRESSURE))? == true;
        let mut eligible = Vec::new();
        for row in rows(field(input, "exporters"))? {
            let id = field(row, "id");
            let pause = self.paused.get(id.as_str().ok_or_else(invalid)?);
            let paused = pause.is_some_and(|p| now < p.until);
            let shed = pressure
                && field(row, "requirement") == "best-effort"
                && pause.is_some_and(|p| p.count >= DRAIN_BACKGROUND_ATTEMPTS);
            if !paused || shed {
                eligible.push(id);
            }
        }
        if command == "backlog" {
            return Ok(json!(self.ready(&json!(eligible), field(input, "force") == true)?));
        }
        let limit = self.max_events * f64::from(DRAIN_BATCHES_PER_STEP);
        let ids = self.queue.dispatch("stepIds", &json!([limit, eligible]))?;
        Ok(if rows(&ids)?.is_empty() { Value::Null } else { ids })
    }

    fn wake(&mut self, input: &Value) -> Outcome {
        let now = now(input)?;
        let mut earliest = None;
        for id in rows(field(input, "ids"))? {
            let Some(pause) = self.paused.get(id.as_str().ok_or_else(invalid)?) else {
                continue;
            };
            if now < pause.until
                && earliest.is_none_or(|time| pause.until < time)
                && field(&self.queue.dispatch("backlog", id)?, "events") != 0
            {
                earliest = Some(pause.until);
            }
        }
        Ok(json!(earliest))
    }

    fn pause(&mut self, input: &Value) -> Outcome {
        let now = now(input)?;
        for id in rows(field(input, "failures"))? {
            let pause = self.paused.entry(id.as_str().ok_or_else(invalid)?.into()).or_default();
            pause.fail(now);
        }
        Ok(Value::Null)
    }

    fn pacing(&self, input: &Value) -> Outcome {
        let pause = self.paused.get(field(input, "id").as_str().ok_or_else(invalid)?);
        let count = pause.map_or(0, |p| p.count);
        let now = now(input)?;
        Ok(json!({"paused":pause.is_some_and(|p| now < p.until),
            "down":count >= DRAIN_BACKGROUND_ATTEMPTS,"tentative":count < DRAIN_BACKGROUND_ATTEMPTS - 1}))
    }

    fn batch(&self, input: &Value) -> Outcome {
        let events = rows(field(input, "keys"))?
            .iter()
            .map(|key| match key {
                Value::Null => Ok(&Value::Null),
                key => self.records.get(&key.as_u64().ok_or_else(invalid)?).ok_or_else(invalid),
            })
            .collect::<Result<Vec<_>, Fault>>()?;
        Ok(json!({"schemaVersion":1,"batchId":input.get("id"),"createdAt":input.get("at"),"events":events}))
    }

    fn outcome(&mut self, mut input: Value) -> Outcome {
        let summary = super::super::flush::summary(
            field(&input, "failed") == true,
            field(&input, "timedOut") == true,
            field(&input, "skipped").clone(),
            field(&input, "progressed") == true,
        );
        let pending = self.queue.dispatch("targetPending", &json!([input.get("targets")]))?;
        let exported = field(&self.counters, "exported").as_u64().ok_or_else(invalid)?;
        let before = field(&input, "before").as_u64().ok_or_else(invalid)?;
        let map = input.as_object_mut().ok_or_else(invalid)?;
        if let Value::Object(fields) = summary {
            map.extend(fields);
        }
        map.insert("pending".into(), pending);
        map.insert("exportedEvents".into(), json!(exported.saturating_sub(before)));
        map.insert(
            "rejectedCritical".into(),
            field(&self.counters, "criticalRejected").clone(),
        );
        Ok(bus::flush(&input))
    }
}

fn failure_plan(input: &Value) -> Value {
    let plan = crate::delivery::delivery_failure_action(
        field(input, "requirement") == "best-effort",
        field(input, "background") == true,
        field(input, "tentative") == true,
    );
    json!({"record":plan.record, "settle":plan.settle, "whenPressured":plan.when_pressured})
}

fn shutdown_order(input: &Value) -> Outcome {
    let count = input
        .as_array()
        .and_then(|rows| u64::try_from(rows.len()).ok())
        .ok_or_else(invalid)?;
    Ok(json!(super::super::shutdown::order(count).collect::<Vec<_>>()))
}
