use ai_agent_sdk::{
    TokioHost,
    core::{
        interop::{TeamResultClaims, team_progress_decision, team_progress_delay, team_progress_report_action},
        io::{
            AbortController, Host,
            bridge::policy::{Effect, Fault},
        },
        team::{OrderedSlots, dispatch},
    },
};
use serde_json::{Value, json};
use std::{error::Error, io};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

fn entries(value: &Value) -> io::Result<&[Value]> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| io::Error::other("expected fixture array"))
}

fn number(value: &Value, key: &str) -> io::Result<u32> {
    let n = field(value, key)
        .as_u64()
        .ok_or_else(|| io::Error::other(format!("missing fixture count {key}")))?;
    u32::try_from(n).map_err(io::Error::other)
}

fn policy(operation: &str, input: &Value, host: &mut Effect<'_>) -> io::Result<Value> {
    dispatch(operation, input, host).map_err(|error| io::Error::other(error.message))
}

#[tokio::test(flavor = "current_thread")]
async fn seeded_push_settlement_order() -> TestResult {
    let records: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/push.json"))?;
    let host = TokioHost::new()?
        .with_callback("settled", async |name, _| Ok(name))
        .with_callback("report", async |name, _| Ok(name))
        .with_callback("synthesize", async |_, _| {
            Ok(json!({"text": "synthesis", "yielded": false}))
        });
    let signal = AbortController::new().signal();
    for record in entries(&records)? {
        let order = entries(field(record, "order"))?;
        let mut pending = OrderedSlots::default();
        let mut notices = Vec::new();
        for (index, worker) in order.iter().enumerate() {
            let worker = host.call("settled", worker.clone(), &signal).await?;
            let slot = match worker.as_str() {
                Some("a") => 1,
                Some("b") => 2,
                Some("c") => 3,
                _ => return Err(io::Error::other("unknown fixture worker").into()),
            };
            pending.insert(slot);
            assert_eq!(pending.drain(8), [slot]);
            notices.push(host.call("report", worker, &signal).await?);
            let busy = index + 1 < order.len();
            let action = join_action(busy)?;
            assert_eq!(action, if busy { "continue" } else { "wake" });
        }
        assert_eq!(json!(notices), *field(record, "notices"));
        assert_eq!(json!(pending.slots()), *field(record, "remaining"));
        let answer = host.call("synthesize", json!(notices), &signal).await?;
        assert_eq!(field(&answer, "text"), field(record, "text"));
        assert_eq!(field(&answer, "yielded"), field(record, "yielded"));
    }
    Ok(())
}

fn join_action(busy: bool) -> io::Result<Value> {
    let mut phase = json!("prepare");
    let mut effects = Vec::new();
    while phase != "decide" {
        phase = policy("teamJoinStep", &phase, &mut |effect, _| {
            assert_eq!(effect, "synthesis");
            Ok(json!(true))
        })?;
        effects.push(phase.clone());
    }
    assert_eq!(
        effects,
        [
            "collaboration",
            "members",
            "closing",
            "idleBeforeFlush",
            "flush",
            "idleAfterFlush",
            "decide",
        ]
    );
    policy("teamJoinAfterDrain", &Value::Null, &mut |effect, _| {
        let result = match effect {
            "workers" => busy,
            "synthesis" => true,
            "preparing" | "inputs" | "reports" | "exhausted" => false,
            _ => return Err(Fault::new("Error", "unexpected join effect")),
        };
        Ok(json!(result))
    })
}

#[test]
fn cancelled_claim_and_bounded_closed_archive() -> TestResult {
    let record: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/claims.json"))?;
    let mut receipts = TeamResultClaims::default();
    let mut released = OrderedSlots::default();
    let lead: Vec<_> = "lead".encode_utf16().collect();
    let worker: Vec<_> = "a".encode_utf16().collect();
    assert!(receipts.claim(&lead, &worker, 1.0));
    assert!(receipts.claim(&lead, &worker, 2.0));
    assert!(!receipts.release(&lead, &worker, 1.0));
    assert!(receipts.release(&lead, &worker, 2.0));
    released.retain(2, 256);
    let outcomes = released
        .drain(1)
        .into_iter()
        .map(|_| json!(["a", {"kind": "completed", "text": "followup"}]))
        .collect::<Vec<_>>();
    assert_eq!(json!(outcomes), *field(&record, "released"));
    assert!(receipts.claim(&lead, &worker, 2.0));
    assert_eq!(
        json!([{"worker": "a", "status": "completed", "text": "followup"}]),
        *field(&record, "next")
    );

    let mut archives = OrderedSlots::default();
    for key in 1..=number(&record, "archiveCount")? {
        archives.retain(key, 256);
    }
    archives.retain(6, 256);
    let retained = archives.slots();
    assert_eq!(retained.len(), 256);
    let selected = [0, 3, 4, 5, 259]
        .into_iter()
        .filter(|slot| retained.contains(&(slot + 1)))
        .map(|slot| {
            let text = if slot == 5 {
                "newest".to_owned()
            } else {
                slot.to_string()
            };
            json!([format!("w{slot}"), {"kind": "completed", "text": text}])
        })
        .collect::<Vec<_>>();
    assert_eq!(json!(selected), *field(&record, "retained"));
    Ok(())
}

#[test]
fn worker_and_queue_admission_boundaries() -> TestResult {
    let records: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/admission.json"))?;
    for record in entries(&records)? {
        let count = number(record, "count")?;
        let admission = policy("teamBatchAdmission", &json!(count), &mut |effect, _| {
            Ok(field(record, effect).clone())
        })?;
        let free = number(&admission, "free")?;
        let names = (0..count).map(|slot| format!("w{slot}")).collect::<Vec<_>>();
        let mut trace = Vec::new();
        let error = if field(&admission, "canAdmit") == &Value::Bool(true) {
            trace.push(format!("reserve:{}", names.join(",")));
            trace.extend((0..free.min(count)).map(|slot| format!("start:w{slot}")));
            trace.extend((free..count).map(|slot| format!("queue:w{slot}")));
            Value::Null
        } else {
            let (max_workers, max_queued, queued) = (
                number(record, "maxWorkers")?,
                number(record, "maxQueued")?,
                number(record, "queued")?,
            );
            trace.extend(names.iter().map(|name| format!("reject:{name}")));
            let head = format!("spawn_agents queue overflow: {free} free slots, {queued} queued");
            json!(format!(
                "{head} (maxWorkers={max_workers}, maxQueued={max_queued}); requested {count}"
            ))
        };
        assert_eq!(json!(trace), *field(record, "trace"));
        assert_eq!(error, *field(record, "error"));
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn progress_cadence_and_stop_precedence() -> TestResult {
    let record: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/progress.json"))?;
    let host = TokioHost::new()?.with_callback("progress", async |value, _| Ok(value));
    let signal = AbortController::new().signal();
    let options = field(&record, "options");
    let duration = number(options, "maxDurationMs")?;
    let interval = number(field(&record, "configured"), "interval_ms")?;
    let stall = number(options, "stalledIntervals")? * interval;
    let mut elapsed = 0;
    let mut reports = 0;
    let mut events = Vec::new();
    let mut hint = Value::Null;
    for step in entries(field(&record, "steps"))? {
        let delay = number(step, "advance")?;
        assert_eq!(
            team_progress_delay(f64::from(interval), f64::from(elapsed), f64::from(duration)),
            f64::from(delay)
        );
        host.sleep(u64::from(delay), &signal).await?;
        elapsed += delay;
        let tool_calls = match field(step, "hint").as_str() {
            Some(path) => {
                hint = progress_hint(path)?;
                1
            }
            None => 0,
        };
        let expiry = team_progress_decision(1, |fact| Ok::<_, io::Error>(fact == 3 && elapsed >= duration))?;
        let (phase, reason) = if expiry == 4 {
            ("stopped", json!("max-duration"))
        } else {
            let action = team_progress_report_action(true, f64::from(elapsed), f64::from(stall));
            assert_eq!(action, 2);
            reports += 1;
            ("report", Value::Null)
        };
        events.push(
            host.call(
                "progress",
                json!({"phase": phase, "reason": reason, "elapsedMs": elapsed, "reportsSent": reports,
                "members": [
                    {"name": "a", "toolCalls": tool_calls, "hint": hint},
                    {"name": "b", "toolCalls": 0, "hint": null}
                ]}),
                &signal,
            )
            .await?,
        );
    }
    assert_eq!(json!(events), *field(&record, "events"));
    Ok(())
}

fn progress_hint(path: &str) -> TestResult<Value> {
    let units = policy("teamProgressHint", &Value::Null, &mut |effect, field| {
        assert_eq!(effect, "property");
        assert_eq!(field, "path");
        Ok(json!(path.encode_utf16().collect::<Vec<_>>()))
    })?;
    Ok(json!(String::from_utf16(&serde_json::from_value::<Vec<u16>>(units)?)?))
}

#[test]
fn replays_seeded_typescript_roster_schedules() -> TestResult {
    let fixtures = serde_json::from_str::<Vec<Value>>(include_str!("../../../tests/fixtures/parity/team/roster.json"))?;
    for fixture in fixtures {
        let mut driver = RosterReplay::new();
        let mut observed = Vec::new();
        for (index, step) in entries(field(&fixture, "steps"))?.iter().enumerate() {
            let slot = u32::try_from(index + 1)?;
            let result = driver.step(step, slot)?;
            observed.push(json!({ "result": result, "members": driver.members()? }));
        }
        assert_eq!(
            json!(observed),
            *field(&fixture, "expected"),
            "seed {}",
            field(&fixture, "seed")
        );
    }
    Ok(())
}

struct RosterReplay {
    roster: ai_agent_sdk::core::team::Roster,
    members: std::collections::HashMap<u32, Value>,
    links: std::collections::HashMap<String, u32>,
}

impl RosterReplay {
    fn new() -> Self {
        Self {
            roster: ai_agent_sdk::core::team::Roster::new("recorded".into(), 3.0),
            members: std::collections::HashMap::new(),
            links: std::collections::HashMap::new(),
        }
    }

    fn command(&mut self, input: Value) -> TestResult<Value> {
        Ok(serde_json::from_str(&self.roster.apply(&input.to_string())?)?)
    }

    fn step(&mut self, step: &Value, slot: u32) -> TestResult<Value> {
        let name = field(step, "name").as_str().ok_or("member name missing")?;
        match field(step, "op").as_str() {
            Some("attach" | "lead" | "link") => self.insert(step, name, slot),
            Some("release" | "reserve") => {
                let reply = self.command(step.clone())?;
                Ok(reply
                    .get("error")
                    .or_else(|| reply.get("value").filter(|_| field(step, "op") == "release"))
                    .cloned()
                    .unwrap_or_default())
            }
            Some("unlink") => {
                if let Some(slot) = self.links.remove(name) {
                    self.command(json!({ "op": "remove", "name": name, "slot": slot }))?;
                }
                Ok(Value::Null)
            }
            Some("detach") => {
                let reply = self.command(json!({ "op": "remove", "local": true, "name": name }))?;
                Ok(if field(&reply, "value").is_null() {
                    json!(format!("unknown local A2A member '{name}'"))
                } else {
                    Value::Null
                })
            }
            Some("clear") => {
                self.command(step.clone())?;
                Ok(Value::Null)
            }
            _ => Err("invalid roster fixture operation".into()),
        }
    }

    fn insert(&mut self, step: &Value, name: &str, slot: u32) -> TestResult<Value> {
        let admitted = self.command(json!({ "op": "admit", "name": name }))?;
        if let Some(error) = admitted.get("error") {
            return Ok(error.clone());
        }
        let local = field(step, "op") != "link";
        let role = match field(step, "op").as_str() {
            Some("lead") => json!("lead"),
            Some("link") => json!("peer"),
            _ => field(&self.command(json!({ "op": "defaultRole" }))?, "value").clone(),
        };
        if role == "lead" {
            let reply = self.command(json!({ "op": "lead" }))?;
            if let Some(error) = reply.get("error") {
                return Ok(error.clone());
            }
        }
        self.command(json!({ "op": "insert", "name": name, "slot": slot, "local": local, "lead": role == "lead" }))?;
        self.members.insert(
            slot,
            json!({ "name": name, "role": role, "kind": if local { "local" } else { "remote" } }),
        );
        if !local {
            self.links.insert(name.into(), slot);
        }
        Ok(Value::Null)
    }

    fn members(&mut self) -> TestResult<Vec<Value>> {
        let mut members = Vec::new();
        for local in [true, false] {
            let reply = self.command(json!({ "op": "slots", "local": local }))?;
            let slots = serde_json::from_value::<Vec<u32>>(field(&reply, "value").clone())?;
            for slot in slots {
                members.push(self.members.get(&slot).ok_or("unknown slot")?.clone());
            }
        }
        Ok(members)
    }
}
