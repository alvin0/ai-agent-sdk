use ai_agent_sdk::{
    TokioHost,
    core::{
        agent_definition::{policy, run},
        io::{AbortSignal, Value},
    },
};
use serde_json::json;
use std::{cell::RefCell, error::Error, io, rc::Rc};

const CONVERSATION: &str = "session-fixture-id";

#[derive(Default)]
struct Session {
    supplied_history: bool,
    supplied_memory: bool,
    conversation: String,
    events: Vec<&'static str>,
    active: bool,
}

impl Session {
    fn construct() -> Result<Self, Box<dyn Error>> {
        let mut session = Self::default();
        policy("sessionConstruct", &Value::Null, &mut |step, _| {
            match step {
                "mode" => return Ok(json!("basic")),
                "conversation" => session.conversation = CONVERSATION.into(),
                "existingHistory" => return Ok(json!(true)),
                "useHistory" => session.supplied_history = true,
                "memoryKind" => return Ok(json!("instance")),
                "useMemory" => session.supplied_memory = true,
                _ => {}
            }
            Ok(Value::Null)
        })?;
        Ok(session)
    }

    fn reset(&mut self) -> Result<(), Box<dyn Error>> {
        policy("sessionReset", &Value::Null, &mut |step, _| {
            match step {
                "active" => return Ok(json!(self.active)),
                "conversation" => self.conversation = "new session".into(),
                "history" => {
                    self.events.clear();
                    self.supplied_history = false;
                }
                "memory" => self.supplied_memory = false,
                _ => {}
            }
            Ok(Value::Null)
        })?;
        Ok(())
    }

    fn resume(before: &Self) -> Result<Self, Box<dyn Error>> {
        let mut resumed = Self::default();
        policy("sessionResume", &Value::Null, &mut |step, _| {
            match step {
                "conversation" => resumed.conversation.clone_from(&before.conversation),
                "history" => resumed.events.clone_from(&before.events),
                _ => {}
            }
            Ok(Value::Null)
        })?;
        Ok(resumed)
    }

    fn snapshot_fields(&self) -> Result<Value, Box<dyn Error>> {
        let mut keys = Value::Null;
        policy("sessionSnapshotCapture", &Value::Null, &mut |step, fields| {
            if step == "object" {
                keys = fields;
            }
            Ok(Value::Null)
        })?;
        Ok(keys)
    }
}

async fn no_compaction(session: &mut Session) -> Result<Value, Box<dyn Error>> {
    let input = json!({"operation": "sessionCompactPublic", "runtime": false});
    policy("sessionPrepareCompact", &input, &mut |step, _| {
        if step == "activate" {
            session.active = true;
        }
        Ok(Value::Null)
    })?;
    let steps = Rc::new(RefCell::new(Vec::new()));
    let mut host = TokioHost::new()?;
    for name in ["prepare", "compact", "release"] {
        let steps = Rc::clone(&steps);
        host = host.with_callback(name, async move |_, _| {
            steps.borrow_mut().push(name);
            Ok(Value::Null)
        });
    }
    let result = run(&host, &AbortSignal::default(), input)
        .await
        .map_err(|error| io::Error::other(error.to_string()))?;
    assert_eq!(*steps.borrow(), ["prepare", "compact", "release"]);
    session.active = false;
    Ok(result)
}

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_session_state_transitions() -> Result<(), Box<dyn Error>> {
    let expected: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/agent-definition/session-js-glue.json"
    ))?;
    let mut session = Session::construct()?;
    assert_eq!(
        expected.get("reused"),
        Some(&json!({ "history": session.supplied_history, "memory": session.supplied_memory }))
    );
    session.events.push("user");
    let compacted = no_compaction(&mut session).await?;
    let fields = session.snapshot_fields()?;
    assert_eq!(
        expected.get("beforeReset"),
        Some(&json!({
            "conversationId": session.conversation, "snapshotKeys": fields, "pending": !session.events.is_empty(),
            "events": session.events, "frozen": true, "result": compacted,
        })),
    );
    let resumed = Session::resume(&session)?;
    session.reset()?;
    assert_eq!(
        expected.get("afterReset"),
        Some(&json!({
            "changedConversation": session.conversation != resumed.conversation,
            "changedHistory": !session.supplied_history,
            "changedMemory": !session.supplied_memory, "pending": !session.events.is_empty(),
            "events": session.events.len(), "idle": !session.active,
        })),
    );
    assert_eq!(
        expected.get("restored"),
        Some(&json!({
            "conversationId": resumed.conversation, "pending": !resumed.events.is_empty(), "events": resumed.events,
        })),
    );
    Ok(())
}

#[test]
fn replays_typescript_session_catalog_decisions() -> Result<(), Box<dyn Error>> {
    let records: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/agent-definition/session-catalog.json"
    ))?;
    for record in records {
        let input = record.get("input").unwrap_or(&Value::Null);
        let mut skill_catalog = false;
        policy("sessionSkills", &Value::Null, &mut |step, _| match step {
            "sourceCount" => Ok(json!(u32::from(input.get("source") == Some(&Value::Bool(true))))),
            "allowedCount" => Ok(json!(input.get("allowed").and_then(Value::as_array).map(Vec::len))),
            "build" => {
                skill_catalog = true;
                Ok(Value::Null)
            }
            _ => Ok(Value::Null),
        })?;
        let mut tools = vec!["primary"];
        let mut team_calls = Vec::new();
        policy("sessionCatalog", &Value::Null, &mut |step, value| {
            match step {
                "skillTools" if skill_catalog => {
                    tools.extend(["load_skill", "search_skill_resources", "read_skill_resource"])
                }
                "teamAccess" | "teamEnabled" => return Ok(input.get("access").cloned().unwrap_or(Value::Null)),
                "teamTools" => {
                    tools.push("team_tool");
                    team_calls.push(format!("member/{}", value.as_str().unwrap_or_default()));
                }
                _ => {}
            }
            Ok(Value::Null)
        })?;
        let actual = json!({ "tools": tools, "skillCatalog": skill_catalog, "teamCalls": team_calls });
        assert_eq!(record.get("output"), Some(&actual));
    }
    Ok(())
}
