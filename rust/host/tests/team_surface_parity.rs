use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortController, Host, bridge::policy::Fault},
        team::TeamSurface,
    },
};
use serde_json::{Value, json};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn get<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

#[derive(Default)]
struct Clock {
    now: u64,
    alarm: Option<(u64, Value)>,
    events: Vec<Value>,
    hint: bool,
}

impl Clock {
    fn date(&self, delay: u64) -> String {
        format!("1970-01-01T00:00:00.{:03}Z", self.now + delay)
    }

    fn progress(&mut self, core: &TeamSurface, event: &str, payload: &Value) -> TestResult<Value> {
        core.call(&format!("progress.{event}"), payload, &mut |kind, value| match kind {
            "now" | "elapsed" => Ok(json!(self.now)),
            "date" => Ok(json!(self.date(value.as_u64().unwrap_or_default()))),
            "workers" => Ok(json!(["a", "b"])),
            "busy" => Ok(json!(true)),
            "snapshot" => Ok(json!({
                "teamId":"progress-test","occurredAt":self.date(0),
                "members": (["a","b"].map(|name| json!({
                    "name":name,"activeRuns":1,"modelCalls":2,"status":"running"
                }))),
            })),
            "sleep" => {
                let delay = get(&value, "delay").as_f64().unwrap_or_default();
                let delay = delay.to_string().parse::<u64>().unwrap_or_default();
                self.alarm = Some((self.now + delay, get(&value, "id").clone()));
                Ok(Value::Null)
            }
            "disarm" => {
                self.alarm = None;
                Ok(Value::Null)
            }
            "emit" => {
                self.events.push(json!({
                    "phase": get(&value, "phase"), "reason": get(&value, "reason"),
                    "elapsedMs": get(&value, "elapsedMs"),
                    "reportsSent": get(&value, "reportsSent"), "targets": get(&value, "targets"),
                    "members": list(get(&value, "members")).iter().map(|member| [
                        get(member, "name"), get(member, "toolCalls"), get(member, "argumentHint"),
                    ]).collect::<Vec<_>>(),
                }));
                Ok(json!(true))
            }
            "property" if value == "path" && self.hint => {
                Ok(json!("src/seed\nfile.ts".encode_utf16().collect::<Vec<_>>()))
            }
            "property" | "subscribe" | "owner" | "bind" | "checkClosed" | "checkOwner" | "aborted" | "closed" => {
                Ok(Value::Null)
            }
            _ => Err(Fault::new("Error", format!("unexpected progress effect {kind}"))),
        })
        .map_err(|error| std::io::Error::other(error.message).into())
    }

    fn observe(&mut self, core: &TeamSurface, event: &str, payload: Value) -> TestResult<Value> {
        core.call(
            &format!("observation.{event}"),
            &payload,
            &mut |kind, value| match kind {
                "now" => Ok(json!(self.now)),
                "date" => Ok(json!(self.date(0))),
                "claim" | "listening" => Ok(json!(true)),
                "runEnd" => Ok(Value::Null),
                "emit" => {
                    self.events.push(value);
                    Ok(Value::Null)
                }
                "addUsage" => {
                    let tokens = list(&value)
                        .iter()
                        .filter_map(|usage| get(usage, "inputTokens").as_f64())
                        .sum::<f64>();
                    Ok(json!({"counters":{"inputTokens":tokens},"overflow":false}))
                }
                _ => Err(Fault::new("Error", format!("unexpected observation effect {kind}"))),
            },
        )
        .map_err(|error| std::io::Error::other(error.message).into())
    }
}

#[tokio::test(flavor = "current_thread")]
async fn progress_seeded_replay() -> TestResult {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/progress-seeded.json"))?;
    let host = TokioHost::new()?;
    let signal = AbortController::new().signal();
    let core = TeamSurface::default();
    let mut clock = Clock::default();
    clock.progress(
        &core,
        "init",
        &json!({"lead":"lead","enabled":true,
        "options":{"minIntervalMs":10,"maxIntervalMs":100,"maxReports":20,"maxDurationMs":200}}),
    )?;
    clock.progress(&core, "begin", &json!({"managed":true}))?;
    clock.progress(&core, "configure", &json!({"interval_ms":10,"targets":["a","a","b"]}))?;
    for step in list(get(&fixture, "steps")) {
        if get(step, "replace") == true {
            clock.progress(&core, "configure", &json!({"interval_ms":11}))?;
        }
        if get(step, "tool") == true {
            clock.hint = true;
            clock.progress(
                &core,
                "activity",
                &json!({"kind":"tool","member":"a","name":"read_file"}),
            )?;
        }
        let end = clock.now + get(step, "advance").as_u64().unwrap_or_default();
        while let Some((then, id)) = clock.alarm.clone().filter(|(then, _)| *then <= end) {
            host.sleep(then - clock.now, &signal).await?;
            clock.now = then;
            clock.alarm = None;
            clock.progress(&core, "tick", &id)?;
        }
        clock.now = end;
    }
    clock.progress(&core, "stop", &json!("host"))?;
    assert!(clock.alarm.is_none());
    assert_numbers(&json!(clock.events), get(&fixture, "events"))?;
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn timeline_seeded_replay() -> TestResult {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/timeline-seeded.json"))?;
    let host = TokioHost::new()?;
    let signal = AbortController::new().signal();
    let core = TeamSurface::default();
    let mut clock = Clock::default();
    clock.observe(
        &core,
        "init",
        json!({"teamId":"seeded-team","parentTeamId":"parent","depth":1}),
    )?;
    let member =
        json!({"name":"worker","agentId":"agent","role":"peer","status":"idle","conversationId":"conversation"});
    clock.observe(&core, "attach", member.clone())?;
    for step in list(get(&fixture, "steps")) {
        let event = |name, phase, date, data| {
            json!({"member":"worker","event":{"name":name,"phase":phase,
            "occurredAt":date,"correlation":{"runId":get(step,"runId"),"conversationId":"conversation"},"data":data}})
        };
        clock.observe(&core, "accepted", json!({"member":"worker","sender":"lead"}))?;
        clock.observe(
            &core,
            "observe",
            event("sdk.agent.run", "start", clock.date(0), Value::Null),
        )?;
        clock.observe(
            &core,
            "observe",
            event("sdk.model.call", "start", clock.date(0), Value::Null),
        )?;
        let duration = get(step, "durationMs").as_u64().unwrap_or_default();
        host.sleep(duration, &signal).await?;
        clock.now += duration;
        clock.observe(
            &core,
            "observe",
            event(
                "sdk.agent.run",
                "end",
                clock.date(0),
                json!({
                    "status":"success","durationMs":duration,
                    "usage":{"reported":{"inputTokens":3},"coverage":{"reported":1},"authoritative":true},
                }),
            ),
        )?;
        clock.observe(
            &core,
            "outcome",
            json!({"member":"worker","outcome":{"kind":"completed","text":"answer"}}),
        )?;
    }
    let snapshot = clock.observe(&core, "snapshot", json!([member]))?;
    assert_numbers(&snapshot, get(&fixture, "view"))?;
    assert_numbers(&json!(clock.events), get(&fixture, "events"))?;
    Ok(())
}

fn assert_numbers(actual: &Value, expected: &Value) -> TestResult {
    match (actual, expected) {
        (Value::Number(a), Value::Number(b)) => assert_eq!(a.as_f64(), b.as_f64()),
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len());
            for (a, b) in a.iter().zip(b) {
                assert_numbers(a, b)?;
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            assert_eq!(a.len(), b.len());
            for (key, a) in a {
                assert_numbers(a, b.get(key).unwrap_or(&Value::Null))?;
            }
        }
        _ => assert_eq!(actual, expected),
    }
    Ok(())
}

#[test]
fn model_schema_seeded_replay() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/model-seeded.json"))?;
    let core = TeamSurface::default();
    for profile in list(&fixture) {
        let input = json!({"eager":get(profile,"eager"),"protected":get(profile,"protected"),"full":true});
        let tools = list(get(profile, "tools"));
        assert_eq!(tools.len(), 4);
        for (operation, expected) in ["tools.spawn", "tools.close", "tools.send", "tools.wait"]
            .into_iter()
            .zip(tools)
        {
            let actual = core
                .call(operation, &input, &mut |kind, _| match kind {
                    "roles" => Ok(json!({})),
                    _ => Err(Fault::new("Error", format!("unexpected model schema effect {kind}"))),
                })
                .map_err(|error| std::io::Error::other(error.message))?;
            for field in ["name", "description", "parameters"] {
                assert_numbers(get(&actual, field), get(expected, field))?;
            }
        }
    }
    Ok(())
}
