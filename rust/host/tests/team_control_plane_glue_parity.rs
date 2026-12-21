use ai_agent_sdk::core::team::{Roster, dispatch};
use serde_json::{Value, json};
use std::error::Error;

#[test]
fn replays_local_delivery_and_detachment() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/team/control-plane-glue.json"
    ))?;
    let mut roster = Roster::new("control-plane".into(), 2.0);
    for (slot, name, lead) in [(1, "lead", true), (2, "worker", false)] {
        roster_command(&mut roster, json!({ "op": "admit", "name": name }))?;
        roster_command(
            &mut roster,
            json!({ "op": "insert", "local": true, "name": name, "slot": slot, "lead": lead }),
        )?;
    }
    let delivery = dispatch(
        "teamDelivery",
        &json!({ "kind": "local", "same": false }),
        &mut |_, _| Ok(json!("quiet")),
    )
    .map_err(|error| error.message)?;
    assert_eq!(delivery, "quiet");
    let content = dispatch("teamMessageContent", &json!(1024), &mut |effect, _| {
        Ok(match effect {
            "bytes" => json!(5),
            "text" => json!("check"),
            _ => Value::Null,
        })
    })
    .map_err(|error| error.message)?;
    assert_eq!(fixture.pointer("/delivery/0/1"), content.pointer("/0/text"));
    assert_eq!(
        roster_command(&mut roster, json!({ "op": "slots", "local": true }))?,
        json!([1, 2])
    );
    assert_eq!(
        roster_command(&mut roster, json!({ "op": "remove", "local": true, "name": "worker" }))?,
        json!(2)
    );
    let remaining = roster_command(&mut roster, json!({ "op": "slots", "local": true }))?;
    assert_eq!(remaining, json!([1]));
    let lead = fixture.pointer("/remaining/0").ok_or("missing lead")?;
    assert_eq!(
        roster_command(&mut roster, json!({ "op": "lookup", "local": true, "name": lead }))?,
        json!(1)
    );
    Ok(())
}

fn roster_command(roster: &mut Roster, command: Value) -> Result<Value, Box<dyn Error>> {
    let response: Value = serde_json::from_str(&roster.apply(&command.to_string())?)?;
    response
        .get("value")
        .cloned()
        .ok_or_else(|| format!("roster reply: {response}").into())
}
