use super::super::super::JsonTeamSessions;
use serde_json::{Value, json};

fn archived_peer() -> Result<(JsonTeamSessions, Value), Box<dyn std::error::Error>> {
    let mut team = JsonTeamSessions::default();
    let stamp = json!({"at":"2026-01-01T00:00:00Z","monotonicMs":1});
    team.configure_managed(
        &json!({
            "identitySeed":"0123456789abcdef0123456789abcdef","teamId":"team",
            "leadName":"lead","leadAgentId":"lead","workerFactoryEffects":true,
            "lead":{"provider":"offline","model":"gpt-6-luna","maxParallel":1,"tools":[]}
        })
        .to_string(),
    )?;
    let (peer, _): (u32, Value) = serde_json::from_str(
        &team.attach_peer(
            &json!({
                "metadata":{"name":"a","agentId":"old"},"session":{"conversationId":"prior"}
            })
            .to_string(),
        )?,
    )?;
    team.record_member_outcome(
        &json!({
            "member":"a","stamp":stamp,"outcome":{"kind":"completed","text":"archived prior evidence"}
        })
        .to_string(),
    )?;
    team.unlink_peer(peer, false)?;
    Ok((team, stamp))
}

#[test]
fn failed_setup_does_not_claim_a_detached_peers_result() -> Result<(), Box<dyn std::error::Error>> {
    let (mut team, stamp) = archived_peer()?;
    let spawn: Value = serde_json::from_str(
        &team.start_control(
            0.0,
            &json!({
                "tool":"spawnBatch","stamp":stamp,"arguments":{"tasks":[{"name":"a","task":"Read"}],"join":true}
            })
            .to_string(),
        )?,
    )?;
    let effect = spawn.pointer("/value/ticket/prepare").ok_or("setup effect")?;
    let member = spawn.pointer("/value/action/args/0/0").ok_or("setup target")?;
    let setup: Value =
        serde_json::from_str(&team.begin_worker_setups(&json!([{"member":member,"stamp":stamp}]).to_string())?)?;
    let id = setup.pointer("/value/0/1/value/id").ok_or("setup ID")?;
    team.finish_worker_setups(
        &json!([{"member":member,"id":id,"stamp":stamp,
        "outcome":{"kind":"failed",
                "message":"setup failed"}}])
        .to_string(),
    )?;
    let response = team.resume_control(
        0.0,
        &json!({
            "ticket":{"prepare":effect},"stamp":stamp,
                "reply":{"key":"prepare","value":{"failed":false,"aborted":false}}
        })
        .to_string(),
    )?;
    assert!(response.contains("setup failed"), "{response}");
    assert!(!response.contains("archived prior evidence"));
    let outcome = team
        .0
        .managed
        .as_mut()
        .and_then(|owner| owner.peers.hosted.archived.get_mut("a"))
        .and_then(|peer| peer.outcome.as_mut())
        .ok_or("retained outcome")?;
    let claim = outcome.take_report(0, "a", 1024.0)?.ok_or("unclaimed result")?;
    assert_eq!(claim.get("text"), Some(&json!("archived prior evidence")));
    assert!(outcome.take_report(0, "a", 1024.0)?.is_none());
    Ok(())
}
