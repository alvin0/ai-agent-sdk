use super::JsonTeamSessions;
use serde_json::{Value, json};

const TRACE: &str = "0123456789abcdef0123456789abcdef";

fn stamp(ms: u32) -> Value {
    json!({"at":"2026-01-01T00:00:00Z","monotonicMs":ms})
}

fn start(member: u32) -> Value {
    json!({"kind":"start","member":member,"input":{
        "stamp":stamp(0),"runId":format!("run-{member}"),"traceId":TRACE
    }})
}

fn model(member: u32, effect: &Value, ms: u32, chunks: &[Value]) -> Value {
    json!({"kind":"resume","member":member,"input":{
        "stamp":stamp(ms),"replies":[{"kind":"model","id":effect,"eof":true,"chunks":chunks}]
    }})
}

fn fixture(delivery: Value) -> Result<(JsonTeamSessions, Value), Box<dyn std::error::Error>> {
    let mut team = JsonTeamSessions::default();
    team.configure_managed(
        &json!({
            "identitySeed":TRACE,"teamId":"team","leadName":"lead","leadAgentId":"lead","delivery":delivery,
            "lead":{"provider":"offline","model":"gpt-6-luna","maxParallel":1,"tools":[]}
        })
        .to_string(),
    )?;
    let admitted: Value = serde_json::from_str(
        &team.spawn_local(&json!({"request":{"name":"worker","task":"Inspect"},"stamp":stamp(0)}).to_string())?,
    )?;
    assert_eq!(admitted.get("member"), Some(&json!(1)), "{admitted}");
    let initial: Value = serde_json::from_str(&team.apply(&json!([start(0), start(1)]).to_string())?)?;
    Ok((team, initial))
}

#[test]
fn disposal_stops_the_lead_join_before_workers_can_publish_again() -> Result<(), Box<dyn std::error::Error>> {
    let (mut team, _) = fixture(json!({}))?;
    let invocation: Value = serde_json::from_str(&team.begin_lead_join()?)?;
    let advance = json!({"invocation":invocation, "stamp":stamp(1)}).to_string();
    let pending: Value = serde_json::from_str(&team.advance_lead_join(&advance)?)?;
    assert_eq!(pending.pointer("/step/action/key"), Some(&json!("wait")));
    team.begin_dispose(&stamp(2).to_string())?;
    let after: Value = serde_json::from_str(&team.advance_lead_join(&advance)?)?;
    // The run of a disposed team has no answer.
    assert_eq!(after.pointer("/step/action/op"), Some(&json!("throw")));
    Ok(())
}

#[test]
fn a_worker_completion_resumes_the_parked_lead_in_the_same_batch() -> Result<(), Box<dyn std::error::Error>> {
    let (mut team, initial) = fixture(json!({}))?;
    let first = initial
        .pointer("/members/0/1/step/effects/0/id")
        .ok_or("lead model effect")?;
    let worker = initial
        .pointer("/members/1/1/step/effects/0/id")
        .ok_or("worker model effect")?;
    let waiting: Value = serde_json::from_str(
        &team.apply(
            &json!([model(
                0,
                first,
                12,
                &[
                    json!({"type":"tool-call-delta","index":0,"id":"wait","name":"wait_agents","argumentsDelta":
            r#"{"targets":["worker"]}"#}),
                    json!({"type":"finish","reason":{"kind":"tool-calls"}}),
                ]
            )])
            .to_string(),
        )?,
    )?;
    assert!(waiting.pointer("/members/0/1/waiting/effect").is_some());
    assert_eq!(waiting.pointer("/members/0/1/step/effects"), Some(&json!([])));
    let settled: Value = serde_json::from_str(
        &team.apply(
            &json!([model(
                1,
                worker,
                25,
                &[
                    json!({"type":"block-end","index":0,"block":{"type":"text","text":"Found evidence"}}),
                    json!({"type":"finish","reason":{"kind":"stop"}}),
                ]
            )])
            .to_string(),
        )?,
    )?;
    assert_eq!(
        settled.pointer("/members/0/1/response/text"),
        Some(&json!("Found evidence"))
    );
    assert_eq!(settled.pointer("/woken/0/0"), Some(&json!(0)));
    let effects = settled.pointer("/woken/0/1/step/effects").ok_or("woken lead effects")?;
    assert!(effects.to_string().contains("Found evidence"));
    assert_eq!(settled.pointer("/woken/0/1/step/effects/0/kind"), Some(&json!("model")));
    Ok(())
}

#[test]
fn a_late_or_early_timer_cannot_complete_a_different_wait() -> Result<(), Box<dyn std::error::Error>> {
    let (mut team, initial) = fixture(json!({}))?;
    let first = initial
        .pointer("/members/0/1/step/effects/0/id")
        .ok_or("lead model effect")?;
    let waiting: Value = serde_json::from_str(
        &team.apply(
            &json!([model(
                0,
                first,
                12,
                &[
                    json!({"type":"tool-call-delta","index":0,"id":"wait","name":"wait_agents","argumentsDelta":
            r#"{"targets":["worker"],"timeout_ms":1}"#}),
                    json!({"type":"finish","reason":{"kind":"tool-calls"}}),
                ]
            )])
            .to_string(),
        )?,
    )?;
    let effect = waiting
        .pointer("/members/0/1/waiting/effect")
        .ok_or("missing timer id")?;
    let tick = |effect: &Value, ms| {
        json!([{"kind":"waitTimer","member":0,"input":{"effect":effect,"stamp":stamp(ms)}}]).to_string()
    };
    let early: Value = serde_json::from_str(&team.apply(&tick(effect, 10_011))?)?;
    assert_eq!(early.pointer("/members/0/1/remaining"), Some(&json!(1.0)));
    let stale: Value = serde_json::from_str(&team.apply(&tick(&json!(0), 10_012))?)?;
    assert_eq!(stale.pointer("/members/0/1/remaining"), Some(&Value::Null));
    let resumed: Value = serde_json::from_str(&team.apply(&tick(effect, 10_012))?)?;
    assert_eq!(
        resumed.pointer("/members/0/1/step/effects/0/kind"),
        Some(&json!("model"))
    );
    assert!(resumed.to_string().contains(r#"timed_out\":true"#));
    Ok(())
}

#[test]
fn explicit_default_and_minimum_wait_are_retained_by_the_coordinator() -> Result<(), Box<dyn std::error::Error>> {
    for (arguments, budget) in [
        (r#"{"targets":["worker"]}"#, 200.0),
        (r#"{"targets":["worker"],"timeoutMs":5}"#, 50.0),
        (r#"{"targets":["worker"],"timeoutMs":300}"#, 200.0),
    ] {
        let (mut team, initial) = fixture(json!({"waitTimeoutMs": 200,"minWaitTimeoutMs":50}))?;
        let first = initial
            .pointer("/members/0/1/step/effects/0/id")
            .ok_or("lead model effect")?;
        let waiting: Value = serde_json::from_str(&team.apply(&json!([model(
            0, first, 12, &[
                json!({"type":"tool-call-delta","index":0,"id":"wait","name":"wait_agents","argumentsDelta":arguments}),
                json!({"type":"finish","reason":{"kind":"tool-calls"}}),
            ],
        )]).to_string())?)?;
        assert_eq!(waiting.pointer("/members/0/1/waiting/delayMs"), Some(&json!(budget)));
    }
    Ok(())
}

#[test]
fn rejected_host_wait_releases_the_receipt_without_consuming_it() -> Result<(), Box<dyn std::error::Error>> {
    let (mut team, initial) = fixture(json!({}))?;
    let worker = initial
        .pointer("/members/1/1/step/effects/0/id")
        .ok_or("worker effect")?;
    let request = json!({"tool":"wait","arguments":{"targets":["worker"]},"stamp":stamp(1)}).to_string();
    let waiting: Value = serde_json::from_str(&team.start_control(0.0, &request)?)?;
    let effect = waiting.pointer("/value/ticket/wait").ok_or("wait effect")?;
    team.apply(
        &json!([model(
            1,
            worker,
            2,
            &[
                json!({"type":"block-end","index":0,"block":{"type":"text","text":"retained"}}),
                json!({"type":"finish","reason":{"kind":"stop"}}),
            ]
        )])
        .to_string(),
    )?;
    let rejected = json!({"ticket":{"wait":effect},"stamp":stamp(3),
                "reply":{"key":"wait","value":{"failed":true,"aborted":false}}})
    .to_string();
    assert!(
        team.resume_control(0.0, &rejected.replace(r#""key":"wait""#, r#""key":"prepare""#))
            .is_err()
    );
    let response: Value = serde_json::from_str(&team.resume_control(0.0, &rejected)?)?;
    assert_eq!(response.pointer("/value/error/code"), Some(&json!("TOOL_FAILED")));
    assert!(team.0.direct_controls.is_empty());
    assert!(team.resume_control(0.0, &rejected).is_err());
    // The lead is still active. Its next explicit wait can collect the receipt once.
    for expected in [
        json!([{"target":"worker","status":"completed","result":"retained"}]),
        json!([]),
    ] {
        let next: Value = serde_json::from_str(&team.start_control(0.0, &request)?)?;
        assert_eq!(next.pointer("/value/action/value/results"), Some(&expected), "{next}");
    }
    Ok(())
}

#[test]
fn quiet_coalesces_and_drains_interim_before_idle() -> Result<(), Box<dyn std::error::Error>> {
    let (mut team, _) = fixture(json!({}))?;
    let mut open = |action: &str| -> Result<Value, Box<dyn std::error::Error>> {
        Ok(serde_json::from_str(&team.advance_lead_join(
            &json!({"open":action,"stamp":stamp(1)}).to_string(),
        )?)?)
    };
    assert_eq!(open("observe")?, json!({"retain":false}));
    let started = open("quiet")?;
    assert_eq!(started.get("kind"), Some(&json!("start")));
    assert_eq!(open("quiet")?, json!({"kind":"join"}));
    assert_eq!(open("observe")?, json!({"retain":true}));
    let advance = json!({"invocation":started.get("invocation"),"running":true,"stamp":stamp(2)}).to_string();
    for kind in ["take", "idle"] {
        let action: Value = serde_json::from_str(&team.advance_lead_join(&advance)?)?;
        assert_eq!(action.pointer("/step/action/key"), Some(&json!(kind)));
        assert_eq!(action.get("order"), Some(&json!([])), "{action}");
    }
    Ok(())
}

#[test]
fn a_host_that_waits_for_the_team_follows_the_run_that_begins() -> Result<(), Box<dyn std::error::Error>> {
    let (mut team, _) = fixture(json!({}))?;
    let mut advance = |input: Value| -> Result<Value, Box<dyn std::error::Error>> {
        Ok(serde_json::from_str(&team.advance_lead_join(&input.to_string())?)?)
    };
    let quiet = advance(json!({"open":"quiet","stamp":stamp(1)}))?;
    let run = advance(json!({"open":"run","stamp":stamp(1)}))?;
    assert_eq!(run.get("kind"), Some(&json!("start")));
    assert_ne!(run.get("invocation"), quiet.get("invocation"));
    let again = advance(json!({"open":"run","stamp":stamp(1)}))?;
    assert_eq!(again.get("kind"), Some(&json!("busy")));
    let followed = advance(json!({"invocation":quiet.get("invocation"),"running":true,"stamp":stamp(2)}))?;
    let own = advance(json!({"invocation":run.get("invocation"),"running":true,"stamp":stamp(2)}))?;
    assert_eq!(followed.pointer("/step/follow"), Some(&json!(true)));
    assert_eq!(own.pointer("/step/follow"), None, "{own}");
    Ok(())
}

#[test]
fn manual_lead_returns_without_synthesis() -> Result<(), Box<dyn std::error::Error>> {
    let mut team = JsonTeamSessions::default();
    team.configure_managed(
        &json!({
            "identitySeed":TRACE,"teamId":"team","leadName":"lead","leadAgentId":"lead","manualLead":true,
            "lead":{"provider":"offline","model":"gpt-6-luna","maxParallel":1,"tools":[]}
        })
        .to_string(),
    )?;
    let started: Value =
        serde_json::from_str(&team.advance_lead_join(&json!({"open":"run","stamp":stamp(1)}).to_string())?)?;
    let advance = json!({"invocation":started.get("invocation"),"running":true,"stamp":stamp(2)});
    let action: Value = serde_json::from_str(&team.advance_lead_join(&advance.to_string())?)?;
    assert_eq!(action.pointer("/step/action/op"), Some(&json!("finish")));
    Ok(())
}
