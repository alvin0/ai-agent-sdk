use super::{Fault, JsonTeamSessions, ManagedFault, WireFault};
use serde_json::{Value, json};

#[test]
fn publishes_ready_members_without_waiting_and_retains_their_sessions() -> Result<(), Box<dyn std::error::Error>> {
    let mut team = JsonTeamSessions::default();
    let config = json!({"provider":"offline","model":"gpt-6-luna","maxParallel":1,"tools":[]});
    team.admit(&json!([{"member":7,"config":config},{"member":9,"config":config}]).to_string())?;
    let stamp = json!({"at":"2026-01-01T00:00:00Z","monotonicMs":0});
    let start = |member, run_id| {
        json!({"kind":"start","member":member,"input":{
            "input":format!("Task for {member}"),"stamp":stamp,
            "runId":run_id,"traceId":"0123456789abcdef0123456789abcdef"
        }})
    };
    for invalid in [7.25, -1.0, f64::INFINITY, f64::NAN, f64::from(u32::MAX) + 1.0] {
        assert!(matches!(
            team.snapshot(invalid),
            Err(WireFault::Run(Fault::CompletionOrder))
        ));
    }
    let first_run = "0123456789abcdef0123456789abcdef";
    let second_run = "fedcba9876543210fedcba9876543210";
    let duplicates = team.apply(&json!([start(7, first_run), start(7, first_run)]).to_string());
    assert!(matches!(
        duplicates,
        Err(ManagedFault::Wire(WireFault::Run(Fault::CompletionOrder)))
    ));
    let openings = json!([start(7, first_run), start(9, first_run)]);
    let publications: Value = serde_json::from_str(&team.apply(&openings.to_string())?)?;
    assert_eq!(
        publications.pointer("/members/0/1/step/effects/0/messages/0/content/0/text"),
        Some(&json!("Task for 7"))
    );
    assert_eq!(
        publications.pointer("/members/1/1/step/effects/0/messages/0/content/0/text"),
        Some(&json!("Task for 9"))
    );
    let done = team.apply(
        &json!([{"kind":"resume","member":9,"input":{
            "stamp":stamp,"replies":[{"kind":"model","id":0,"eof":true,"chunks":[
                {"type":"block-end","index":0,"block":{"type":"text","text":"worker nine"}},
                {"type":"finish","reason":{"kind":"stop"}}
            ]}]
        }}])
        .to_string(),
    )?;
    let publication: Value = serde_json::from_str(&done)?;
    assert_eq!(
        publication.pointer("/members/0/1/response/text"),
        Some(&json!("worker nine"))
    );
    assert!(matches!(
        team.remove(7.0),
        Err(ManagedFault::Wire(WireFault::Run(Fault::AlreadyStarted)))
    ));
    let followup = team.apply(&json!([start(9, second_run)]).to_string())?;
    let publication: Value = serde_json::from_str(&followup)?;
    assert_eq!(
        publication.pointer("/members/0/1/step/effects/0/messages/1/content/0/text"),
        Some(&json!("worker nine"))
    );
    assert_eq!(publication.pointer("/members/0/1/step/effects/0/id"), Some(&json!(1)));
    Ok(())
}

fn check_direct_launch(admitted: &Value) {
    let launch = json!({"setup":false});
    assert_eq!(admitted.get("launch"), Some(&launch));
    assert_eq!(admitted.pointer("/ready/0"), admitted.get("member"));
}

#[test]
fn reporting_tool_settles_and_delivers_without_a_host_effect() -> Result<(), Box<dyn std::error::Error>> {
    let mut team = JsonTeamSessions::default();
    let at = "2026-01-01T00:00:00Z";
    let config = json!({
        "identitySeed":"0123456789abcdef0123456789abcdef",
        "teamId":"team","leadName":"lead","leadAgentId":"lead-agent","workerTools":"reporting",
        "lead":{"provider":"offline","model":"gpt-6-luna","maxParallel":1,"tools":[]}
    });
    team.configure_managed(&config.to_string())?;
    let stamp = json!({"at":at,"monotonicMs":0.25});
    let admitted: Value = serde_json::from_str(
        &team.spawn_local(&json!({"request":{"name":"worker","task":"Investigate"},"stamp":stamp}).to_string())?,
    )?;
    assert_eq!(admitted.get("member"), Some(&json!(1)), "{admitted}");
    check_direct_launch(&admitted);
    let view: Value = serde_json::from_str(&team.worker_at("worker")?)?;
    assert_eq!(view.get("active"), Some(&json!(true)));
    let first: Value = serde_json::from_str(
        &team.apply(
            &json!([{
                "kind":"start","member":1,"input":{
                    "stamp":stamp,"runId":"0123456789abcdef0123456789abcdef",
                    "traceId":"0123456789abcdef0123456789abcdef"
                }
            }])
            .to_string(),
        )?,
    )?;
    let model = first
        .pointer("/members/0/1/step/effects/0/id")
        .ok_or("missing model request")?;
    let chunks = [
        json!({"type":"tool-call-delta","index":0,"id":"report","name":"send_input","argumentsDelta":
            json!({"target":"lead","message":"Found the cause"}).to_string()}),
        json!({"type":"finish","reason":{"kind":"tool-calls"}}),
    ];
    let next: Value = serde_json::from_str(
        &team.apply(
            &json!([{
                "kind":"resume","member":1,"input":{
                    "stamp":stamp,"replies":[{"kind":"model","id":model,"eof":true,"chunks":chunks}]
                }
            }])
            .to_string(),
        )?,
    )?;
    assert_eq!(next.pointer("/members/0/1/step/effects/0/kind"), Some(&json!("model")));
    let rows: Value = serde_json::from_str(&team.mailbox_view()?)?;
    assert_eq!(rows.as_array().map(Vec::len), Some(2));
    assert_eq!(rows.pointer("/0/content/1/text"), Some(&json!("Investigate")));
    assert_eq!(rows.pointer("/0/sender"), Some(&json!("lead")));
    assert_eq!(rows.pointer("/0/target"), Some(&json!("worker")));
    assert_eq!(rows.pointer("/1/content/1/text"), Some(&json!("Found the cause")));
    assert_eq!(rows.pointer("/1/sender"), Some(&json!("worker")));
    assert_eq!(rows.pointer("/1/target"), Some(&json!("lead")));
    assert!(team.checkpoint(0.0)?.contains("Found the cause"));
    assert!(team.checkpoint(1.0)?.contains(r#""accepted":true"#));
    Ok(())
}

#[test]
fn full_event_queue_stops_a_managed_spawn_before_admission() -> Result<(), Box<dyn std::error::Error>> {
    let config = json!({
        "identitySeed":"0123456789abcdef0123456789abcdef",
        "teamId":"team","leadName":"lead","leadAgentId":"lead-agent",
        "lead":{"provider":"offline","model":"gpt-6-luna","maxParallel":1,"tools":[]}
    });
    let stamp = json!({"at":"2026-01-01T00:00:00Z","monotonicMs":0});
    let start = json!([{"kind":"start","member":0,"input":{
        "input":"Organize the work","stamp":stamp,
        "runId":"0123456789abcdef0123456789abcdef",
        "traceId":"0123456789abcdef0123456789abcdef",
        "spanId":"0123456789abcdef"
    }}]);
    for limit in 1..=24 {
        let mut team = JsonTeamSessions::default();
        team.configure_managed(&config.to_string())?;
        let queue = super::RunEvents::new(f64::from(limit), 50_000.0)?;
        team.bind_stream(0.0, &queue)?;
        let opening: Value = serde_json::from_str(&team.apply(&start.to_string())?)?;
        let Some(model) = opening.pointer("/members/0/1/step/effects/0/id") else {
            continue;
        };
        let chunks = [
            json!({"type":"tool-call-delta","index":0,"id":"spawn","name":"spawn_agent","argumentsDelta":
                json!({"name":"worker","task":"Investigate"}).to_string()}),
            json!({"type":"finish","reason":{"kind":"tool-calls"}}),
        ];
        let next: Value = serde_json::from_str(
            &team.apply(
                &json!([{
                    "kind":"resume","member":0,"input":{
                        "stamp":stamp,"replies":[{"kind":"model","id":model,"eof":true,"chunks":chunks}]
                    }
                }])
                .to_string(),
            )?,
        )?;
        assert_eq!(
            next.pointer("/members/0/1/failure/kind"),
            Some(&json!("event-buffer-overflow"))
        );
        assert_eq!(team.workers()?, "[]");
        return Ok(());
    }
    Err("no tested event limit admitted the model opening".into())
}

mod wait;

#[test]
fn drive_lease_covers_host_handoff_and_failed_binding_is_atomic() -> Result<(), Box<dyn std::error::Error>> {
    let mut team = JsonTeamSessions::default();
    let events = super::RunEvents::new(10.0, 10_000.0)?;
    assert!(team.acquire_drive(0.0, Some(&events)).is_err());
    assert!(!team.drive_busy(None)?);
    let config = json!({"provider":"offline","model":"gpt-6-luna","maxParallel":1,"tools":[]});
    team.admit(&json!([{"member":0,"config":config}]).to_string())?;
    assert!(team.acquire_drive(0.0, None)?);
    assert!(!team.acquire_drive(0.0, Some(&events))?);
    assert!(team.drive_busy(Some(0.0))?);
    assert!(!team.drive_busy(Some(1.0))?);
    team.release_drive(0.0)?;
    assert!(team.acquire_drive(0.0, Some(&events))?);
    team.release_drive(0.0)?;
    assert!(!team.drive_busy(None)?);
    Ok(())
}

#[test]
fn worker_shares_a_record_without_cloning_the_lead_transcript() -> Result<(), Box<dyn std::error::Error>> {
    let mut team = JsonTeamSessions::default();
    let run = "0123456789abcdef0123456789abcdef";
    let stamp = json!({"at":"2026-12-17T00:00:00Z","monotonicMs":0.25});
    let config = json!({
        "identitySeed":run, "teamId":"team","leadName":"lead","leadAgentId":"lead-agent",
        "workerTools":"reporting","openedAt":stamp,
        "memory":{"seed":[{"kind":"objective","id":"goal","text":"audit"}]},
        "lead":{"provider":"offline","model":"gpt-6-luna","maxParallel":1,"tools":[]}
    });
    team.configure_managed(&config.to_string())?;
    let request = json!({"name":"worker","task":"Investigate","fork":"memory"});
    team.spawn_local(&json!({"request":request,"stamp":stamp}).to_string())?;
    let first = team.apply(
        &json!([{"kind":"start","member":1,"input":{
            "stamp":stamp,"runId":run,"traceId":run
        }}])
        .to_string(),
    )?;
    let before: Value = serde_json::from_str(&first)?;
    let effect = before.pointer("/members/0/1/step/effects/0").ok_or("no request")?;
    assert!(effect.to_string().contains("[objective /root goal] audit"));
    let chunks = [
        json!({"type":"tool-call-delta","index":0,"id":"write","name":"memory_note","argumentsDelta":
            json!({"kind":"fact","text":"verified"}).to_string()}),
        json!({"type":"finish","reason":{"kind":"tool-calls"}}),
    ];
    let next = team.apply(
        &json!([{"kind":"resume","member":1,"input":{
            "stamp":stamp,"replies":[{"kind":"model","id":effect.get("id"),"eof":true,"chunks":chunks}]
        }}])
        .to_string(),
    )?;
    assert!(next.contains("[fact /root/worker note:2] verified"));
    let lead = team.apply(
        &json!([{"kind":"start","member":0,"input":{
            "input":"synthesize","stamp":stamp,"runId":run,"traceId":run
        }}])
        .to_string(),
    )?;
    assert!(lead.contains("[fact /root/worker note:2] verified"));
    assert!(!team.snapshot(0.0)?.contains("team-memory"));
    Ok(())
}

#[test]
fn live_spawn_issues_the_tool_deadline_before_factory_admission() -> Result<(), Box<dyn std::error::Error>> {
    let mut team = JsonTeamSessions::default();
    let trace = "0123456789abcdef0123456789abcdef";
    let config = json!({
        "identitySeed":trace, "liveSettlement":true, "workerFactoryEffects":true, "spawnTimeoutMs":60,
        "teamId":"team","leadName":"lead","leadAgentId":"lead-agent",
        "lead":{"provider":"offline","model":"gpt-6-luna","maxParallel":1,"tools":[]}
    });
    team.configure_managed(&config.to_string())?;
    let stamp = json!({"at":"2026-01-01T00:00:00Z","monotonicMs":0});
    let start = json!([{"kind":"start","member":0,"input":{
        "input":"Organize the work","stamp":stamp,"runId":trace,"traceId":trace,"spanId":"0123456789abcdef"
    }}]);
    let opening: Value = serde_json::from_str(&team.apply(&start.to_string())?)?;
    let model = opening.pointer("/members/0/1/step/effects/0/id").ok_or("model")?;
    let resume =
        |reply: Value| json!([{"kind":"resume","member":0,"input":{"stamp":stamp,"replies":[reply]}}]).to_string();
    let next = resume(json!({"kind":"model","id":model,"eof":true,"chunks":[
        {"type":"tool-call-delta","index":0,"id":"spawn","name":"spawn_agent",
            "argumentsDelta":json!({"name":"worker","task":"Investigate"}).to_string()},
        {"type":"finish","reason":{"kind":"tool-calls"}}
    ]}));
    let next: Value = serde_json::from_str(&team.apply(&next)?)?;
    let prepare = next.pointer("/members/0/1/step/effects/0").ok_or("prepare")?;
    assert_eq!(prepare.get("kind"), Some(&json!("prepareTool")));
    let body = resume(json!({"kind":"toolPrepared","id":prepare.get("id"),
        "preparation":{"kind":"ready","args":1,"mode":"exclusive"}}));
    let body: Value = serde_json::from_str(&team.apply(&body)?)?;
    let start = body.pointer("/members/0/1/step/effects/0").ok_or("start")?;
    assert_eq!(start.get("kind"), Some(&json!("startTool")));
    assert_eq!(
        start.pointer("/deadline/milliseconds").and_then(Value::as_f64),
        Some(60.0)
    );
    assert_eq!(team.workers()?, "[]");
    Ok(())
}

#[test]
fn live_control_deadlines_include_both_batch_stages_and_wait_grace() -> Result<(), Box<dyn std::error::Error>> {
    use crate::team::managed_catalog::Tool;
    let mut team = JsonTeamSessions::default();
    let config = json!({
        "identitySeed":"0123456789abcdef0123456789abcdef","liveSettlement":true,"workerFactoryEffects":true,
        "teamId":"team","leadName":"lead","leadAgentId":"lead-agent",
        "spawnTimeoutMs":60,"workerTimeoutMs":2000,"delivery":{"waitTimeoutMs":5000},
        "lead":{"provider":"offline","model":"gpt-6-luna","maxParallel":1,"tools":[]}
    });
    team.configure_managed(&config.to_string())?;
    let coordinator = team.0.managed.as_ref().ok_or("missing coordinator")?;
    let mut offer = coordinator.offered_controls(super::MemberId::LEAD);
    assert_eq!(offer.body_timeout(Tool::SpawnBatch), Some(5060.0));
    assert_eq!(offer.body_timeout(Tool::Close), Some(2000.0));
    assert_eq!(offer.body_timeout(Tool::Wait), Some(6000.0));
    assert_eq!(offer.body_timeout(Tool::Send), None);
    let maximum = crate::leaf::constants::MAX_TIMER_MS;
    offer.wait_timeout_ms = Some(maximum);
    assert_eq!(offer.body_timeout(Tool::SpawnBatch), Some(f64::from(maximum)));
    assert_eq!(offer.body_timeout(Tool::Wait), Some(f64::from(maximum)));
    offer.wait_timeout_ms = None;
    assert_eq!(offer.body_timeout(Tool::SpawnBatch), None);
    assert_eq!(offer.body_timeout(Tool::Wait), None);
    Ok(())
}
