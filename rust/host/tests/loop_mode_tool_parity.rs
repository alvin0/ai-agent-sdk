use ai_agent_sdk::{
    TokioHost,
    core::{
        agent_loop::config,
        execution::policy::{budget_reminders, turn_steps_available},
        io::{AbortSignal, Host},
        mode::user_input::{InputSettlement, input_settlement, timeout_message},
        permission::{ApprovalPolicy, PreToolPolicy, approval_policy, pre_tool_policy},
        tool::{
            errors as tool_errors, grant,
            program_results::{admit, expired},
        },
    },
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn num(value: &Value) -> f64 {
    value.as_f64().unwrap_or(f64::INFINITY)
}

#[test]
fn work_state_matches_typescript() -> Result {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/agent-loop/work-state.json"
    ))?;
    let defaults = config::dispatch("turnDefaults", &Value::Null, &mut |_, _| Ok(Value::Null))?;
    for row in list(&fixture) {
        let input = field(row, "input");
        let output = field(row, "output");
        let bounds = |key| field(input, "bounds").get(key).unwrap_or_else(|| field(&defaults, key));
        let reminders = budget_reminders(
            list(bounds("toolBudgetRemindAt")).filter_map(Value::as_f64),
            num(bounds("maxToolCalls")),
        );
        let expected = list(field(output, "reminders"))
            .filter_map(Value::as_f64)
            .collect::<Vec<_>>();
        assert_eq!(reminders, expected);
        let limit = field(input, "finalize")
            .as_f64()
            .unwrap_or_else(|| num(bounds("maxSteps")));
        let steps = num(field(input, "steps")) - num(field(input, "retried"));
        let aborted = field(input, "abort") == true;
        assert_eq!(
            json!(turn_steps_available(true, steps, limit, aborted)),
            *field(output, "canStart")
        );
        assert_eq!(steps + 1.0, num(field(field(output, "position"), "workStep")));
    }
    Ok(())
}

#[test]
fn code_mode_narrowing_matches_typescript() -> Result {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/code-mode/core-scope.json"))?;
    for row in list(&fixture) {
        let input = field(row, "input");
        let agent = field(input, "agent");
        let session = field(input, "session");
        let calls = field(session, "maxCalls").as_f64();
        let cap = field(agent, "maxCalls").as_f64().or(Some(1_000.0));
        let base = field(agent, "allow");
        let outside =
            base.is_array() && list(field(session, "allow")).any(|item| !list(base).any(|value| value == item));
        let widens = field(session, "exposure") == "both" && field(agent, "exposure") != "both";
        let outcome = field(row, "outcome");
        assert_eq!(
            grant::code_mode_access(outside, calls, cap, widens),
            field(outcome, "message") != "Session widens code mode access"
        );
    }
    Ok(())
}

#[test]
fn tool_error_projection_matches_typescript() -> Result {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/tool/error-rendering.json"))?;
    for row in list(field(&fixture, "exceptions")) {
        let kind = text(field(row, "kind"));
        let public_only = field(row, "publicOnly") == true;
        assert_eq!(
            tool_errors::disposition(kind == "fatal"),
            text(field(row, "disposition"))
        );
        let hides = tool_errors::hide_exception(public_only, kind == "respond-to-model");
        assert_eq!(!hides, field(row, "same") == true);
        if hides {
            assert_eq!(tool_errors::PRIVATE_PROGRAM_FAILURE, text(field(row, "message")));
        }
    }
    for row in list(field(&fixture, "rows")) {
        let kind = text(field(row, "kind"));
        if matches!(kind, "default" | "blank" | "throws") {
            let error = field(field(row, "input"), "error");
            let rendered = tool_errors::default_rendering(text(field(error, "code")), text(field(error, "message")));
            let actual = list(field(field(row, "output"), "content"))
                .next()
                .ok_or("missing content")?;
            assert_eq!(rendered, text(field(actual, "text")));
        }
    }
    Ok(())
}

#[test]
fn tool_approval_decisions_match_typescript() -> Result {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/tool/authorization.json"))?;
    for row in list(&fixture) {
        let kind = text(field(row, "kind"));
        let outcome = field(row, "outcome");
        let result = field(outcome, "result");
        match kind {
            "allow" | "broker-allow" | "replace" => {
                assert_eq!(approval_policy("allow"), ApprovalPolicy::Allow);
                assert!(result.is_null());
            }
            "deny" | "broker-deny" | "missing" => {
                assert_eq!(approval_policy("deny"), ApprovalPolicy::Deny);
                assert_eq!(field(field(field(result, "result"), "error"), "code"), "TOOL_DENIED");
            }
            "abort" => {
                assert_eq!(approval_policy("abort"), ApprovalPolicy::Abort);
                assert_eq!(field(outcome, "code"), "TOOL_ABORTED");
            }
            "replace-invalid" => {
                assert_eq!(pre_tool_policy("deny"), PreToolPolicy::Deny);
                assert_eq!(
                    field(field(field(result, "result"), "error"), "code"),
                    "INVALID_ARGUMENTS"
                );
            }
            _ => assert_eq!(field(outcome, "same"), true),
        }
    }
    Ok(())
}

#[tokio::test]
async fn input_settlement_matches_typescript_with_tokio_host() -> Result {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/deep-mode/user-input-tool.json"
    ))?;
    let host = TokioHost::new()?.with_callback("input", async |response, _| Ok(response));
    let signal = AbortSignal::default();
    for row in list(field(&fixture, "rows")) {
        let kind = text(field(row, "kind"));
        let result = field(field(row, "outcome"), "result");
        if result.is_null() {
            continue;
        }
        let timed_out = kind == "timeout";
        let abort = kind == "aborted" || timed_out;
        let projected = host
            .call("input", json!({"abort": abort, "timedOut": timed_out}), &signal)
            .await?;
        match input_settlement(
            field(&projected, "abort") == true,
            field(&projected, "timedOut") == true,
        ) {
            InputSettlement::Timeout => assert_eq!(text(field(result, "reason")), timeout_message(1.0)),
            InputSettlement::Aborted => assert_eq!(field(result, "aborted"), true),
            InputSettlement::Answered => assert!(field(result, "answers").is_object()),
        }
    }
    Ok(())
}

struct Retained<'a> {
    owner: &'a str,
    value: &'a Value,
    bytes: f64,
    at: f64,
}

#[derive(Default)]
struct Retention<'a> {
    entries: BTreeMap<String, Retained<'a>>,
    now: f64,
    counter: u32,
    closed: bool,
}

impl<'a> Retention<'a> {
    fn bytes(&self) -> f64 {
        self.entries.values().map(|entry| entry.bytes).sum()
    }

    fn save(&mut self, limits: &Value, owner: &'a str, value: &'a Value) -> Value {
        if self.closed {
            return json!({"refused":"closed"});
        }
        let ttl = num(field(limits, "ttlMs"));
        self.entries.retain(|_, entry| !expired(self.now, entry.at + ttl));
        let bytes = f64::from(u32::try_from(value.to_string().len()).unwrap_or(u32::MAX));
        let size = f64::from(u32::try_from(self.entries.len()).unwrap_or(u32::MAX));
        if let Err(reason) = admit(
            (bytes, num(field(limits, "maxEntryBytes"))),
            (size, num(field(limits, "maxEntries"))),
            (self.bytes(), num(field(limits, "maxTotalBytes"))),
        ) {
            return json!({"refused": reason.code()});
        }
        self.counter += 1;
        let handle = format!("h{}", self.counter);
        self.entries.insert(
            handle.clone(),
            Retained {
                owner,
                value,
                bytes,
                at: self.now,
            },
        );
        json!({"handle": handle})
    }

    fn load(&mut self, limits: &Value, (owner, handle): (&str, &str), stale: bool) -> Value {
        if self.closed {
            return json!({"kind":"unavailable","reason":"closed"});
        }
        let Some(entry) = self.entries.get(handle).filter(|entry| entry.owner == owner) else {
            return json!({"kind":"unavailable","reason":"unknown"});
        };
        if expired(self.now, entry.at + num(field(limits, "ttlMs"))) {
            self.entries.remove(handle);
            return json!({"kind":"unavailable","reason":"expired"});
        }
        if stale {
            return json!({"kind":"unavailable","reason":"stale"});
        }
        let stored_at = entry.at.to_string().parse::<Value>().unwrap_or(Value::Null);
        json!({
            "kind":"found", "value": entry.value, "schema": "validated",
            "provenance": { "toolName":"child", "callId":"call", "parentCallId":"parent", "storedAt": stored_at }
        })
    }
}

#[test]
fn retention_policy_matches_typescript() -> Result {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/tool/program-results.json"))?;
    let limits = field(&fixture, "limits");
    let mut store = Retention::default();
    for row in list(field(&fixture, "rows")) {
        let step = field(row, "step").as_array().ok_or("missing retention step")?;
        let [kind, args @ ..] = step.as_slice() else {
            return Err("empty retention step".into());
        };
        let owner = args.first().map_or("", text);
        let value = args.get(1).unwrap_or(&Value::Null);
        let handle = text(value);
        let actual = match text(kind) {
            "save" => store.save(limits, owner, value),
            "load" => store.load(limits, (owner, handle), args.get(2).is_some()),
            "release" => {
                let found = store.entries.get(handle).is_some_and(|entry| entry.owner == owner);
                if found {
                    store.entries.remove(handle);
                }
                json!(found)
            }
            "time" => {
                store.now = args.first().map_or(0.0, num);
                Value::Null
            }
            "close" => {
                store.closed = true;
                store.entries.clear();
                Value::Null
            }
            _ => return Err("unknown retention step".into()),
        };
        assert_eq!(&actual, field(row, "result"));
        assert_eq!(json!(store.entries.len()), *field(row, "size"));
        assert_eq!(store.bytes(), num(field(row, "bytes")));
    }
    Ok(())
}
