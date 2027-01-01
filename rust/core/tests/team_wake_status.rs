//! Observe the request before the host polls its first task.
use serde_json::{Value, json};

type Test = Result<(), Box<dyn std::error::Error>>;

#[test]
fn requested_before_a_runner_is_polled_already_counts_as_running() -> Test {
    use ai_agent_sdk_core::run_engine::{
        agent::{Definition, Moment},
        resident::{Connected, ControlResult, DefinedMember, Profile},
    };
    let now = || Moment {
        elapsed_ms: 0.,
        at: "2026-12-31T00:00:00Z".into(),
    };
    let mut team = Connected::new("desk".into(), now())?;
    let entries = ["author", "reader"].map(|name| DefinedMember {
        agent_id: name.into(),
        role: None,
        name: None,
        session: (),
    });
    let ports = team.connect(entries.into(), now(), |member| {
        Ok(((), Profile::default(), member.name, "chat".into()))
    })?;
    let (slot, _) = ports.first().ok_or("missing author")?;
    let mut definition = Definition::new("author".into());
    let tools = Profile::default().install(&mut definition, ("desk", "author"), team.wait_limits())?;
    let tool = |name: &str| {
        tools
            .iter()
            .find(|tool| tool.schema().name == name)
            .ok_or("missing control")
    };
    let action =
        tool("followup_task")?.call(&mut team, *slot, (json!({"target":"reader","message":"queued"}), now()))?;
    let ControlResult::Local(mut delivery) = action else {
        return Err("expected local delivery".into());
    };
    let target = delivery.slot();
    team.enqueue(target, delivery.message()?)?;
    let (_, wake) = team.injected(*delivery, now())?;
    assert_eq!(wake, Some(target));
    let ControlResult::Ready(agents) = tool("list_agents")?.call(&mut team, *slot, (json!({}), now()))? else {
        return Err("expected roster".into());
    };
    let expected: Value = serde_json::from_str(include_str!("../../consumer/tests/team_wakes.json"))?;
    assert_eq!(agents.pointer("/1/status"), expected.get("requested"));
    Ok(())
}
