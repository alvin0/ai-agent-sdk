use ai_agent_sdk::core::{
    accounting::{lifecycle::RunLifecycle, transactions},
    io::bridge::policy::Fault,
};
use serde_json::{Value, json};
use std::{collections::HashMap, error::Error};

#[test]
fn replays_recorded_ledger_transactions() -> Result<(), Box<dyn Error>> {
    let record: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/accounting/transactions.json"
    ))?;
    for row in array(&record, "cases")? {
        let strict = row.get("defectMode").and_then(Value::as_str) == Some("test");
        let mut host = Ledger {
            strict,
            ..Ledger::default()
        };
        let steps = array(&record, "operations")?
            .iter()
            .map(|step| host.play(step))
            .collect::<Vec<_>>();
        assert_eq!(Some(&json!(steps)), row.get("steps"));
        for slot in host.slots.values() {
            host.lifecycle.close_open_operation(*slot);
        }
        assert_eq!(
            Some(host.lifecycle.final_status("success")),
            row.pointer("/final/status").and_then(Value::as_str)
        );
        host.lifecycle.close();
        let late = host.play(&json!(["start", "hook", "late"]));
        assert_eq!(Some(&late), row.get("late"));
    }
    Ok(())
}

#[derive(Default)]
struct Ledger {
    lifecycle: RunLifecycle,
    slots: HashMap<String, u32>,
    strict: bool,
}

impl Ledger {
    fn play(&mut self, step: &Value) -> Value {
        let item = |index| step.get(index).and_then(Value::as_str).unwrap_or_default();
        let (result, code) = if item(0) == "start" {
            self.start(item(1), item(2))
        } else {
            self.end(item(1), item(2))
        };
        match result {
            Ok(value) => value,
            Err(fault) if fault.name == "AgentSdkError" => json!({
                "name": fault.name, "message": fault.message, "code": code,
            }),
            Err(fault) => json!({ "name": fault.name, "message": fault.message }),
        }
    }

    fn start(&mut self, kind: &str, id: &str) -> (Result<Value, Fault>, &'static str) {
        let mut code = "LEDGER_STATE_INVALID";
        let result = transactions::dispatch("ledgerStart", &json!(kind), &mut |effect, payload| match effect {
            "id" => Ok(json!(id)),
            "has" => Ok(json!(self.slots.contains_key(id))),
            "reserveTool" => Ok(if self.lifecycle.reserve_tool(1.0) {
                Value::Null
            } else {
                json!(1)
            }),
            "limit" => {
                code = "LEDGER_LIMIT_EXCEEDED";
                Err(Fault::new("AgentSdkError", text(&payload)))
            }
            "commit" => {
                self.slots.insert(id.into(), self.lifecycle.record_operation());
                Ok(Value::Null)
            }
            "open" | "capture" => Ok(Value::Null),
            _ => self.common(effect, &payload),
        });
        (result, code)
    }

    fn end(&mut self, id: &str, status: &str) -> (Result<Value, Fault>, &'static str) {
        let slot = self.slots.get(id).copied();
        let result = transactions::dispatch(
            "ledgerEnd",
            &json!({"id": id, "status": status}),
            &mut |effect, payload| match effect {
                "operation" => Ok(slot.map_or(Value::Null, |slot| {
                    json!({
                        "kind": if id.starts_with("tool-") { "tool" } else { "hook" },
                        "ended": self.lifecycle.operation_status(slot).is_some(),
                    })
                })),
                "status" => Ok(json!(status)),
                "clock" => Ok(json!(0)),
                "mark" => {
                    if let Some(slot) = slot {
                        self.lifecycle.end_operation(slot, text(&payload));
                    }
                    Ok(Value::Null)
                }
                "span" | "publish" => Ok(Value::Null),
                _ => self.common(effect, &payload),
            },
        );
        (result, "LEDGER_STATE_INVALID")
    }

    fn common(&mut self, effect: &str, payload: &Value) -> Result<Value, Fault> {
        match effect {
            "closed" => Ok(json!(self.lifecycle.closed())),
            "strict" => Ok(json!(self.strict)),
            "throwDefect" => Err(Fault::new("AgentSdkError", text(payload))),
            "reportDefect" => {
                self.lifecycle.defect();
                Ok(Value::Null)
            }
            _ => Err(Fault::new("Error", format!("Unexpected effect {effect}"))),
        }
    }
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn array<'a>(value: &'a Value, key: &str) -> Result<&'a [Value], Box<dyn Error>> {
    Ok(value.get(key).and_then(Value::as_array).ok_or("recording array")?)
}
