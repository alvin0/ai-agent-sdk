use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, Host, HostError},
        memory::compactor,
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, error::Error, future::ready, rc::Rc};

type TestResult = Result<(), Box<dyn Error>>;

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_compaction_plans() -> TestResult {
    let rows: Vec<Value> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/memory/compaction.json"))?;
    for row in rows {
        let replay = Replay::new(&row);
        let result = replay.play().await?;
        check_result(result, field(&row, "result"));
        assert_eq!(json!(*replay.effects.borrow()), field(&row, "effects"));
        assert_eq!(json!(*replay.entries.borrow()), field(&row, "entries"));
    }
    Ok(())
}

fn check_result(mut result: Value, expected: Value) {
    if let Some(fields) = result.as_object_mut() {
        fields.remove("compactionId");
    }
    for key in [
        "thresholdTokens",
        "estimatedTokensBefore",
        "estimatedTokensAfter",
        "estimatedNonCompactableTokens",
    ] {
        if let Some(value) = result.get_mut(key) {
            assert_eq!(value.as_f64(), expected.get(key).and_then(Value::as_f64));
            *value = field(&expected, key);
        }
    }
    assert_eq!(result, expected);
}

async fn overflow(inner: Rc<TokioHost>) -> Result<Value, HostError> {
    run(inner.as_ref(), "context-overflow")
        .await
        .map_err(HostError::Callback)
}

async fn run(host: &impl Host, trigger: &str) -> Result<Value, Value> {
    let options = serde_json::from_value(json!({"trigger":trigger})).map_err(|error| json!(error.to_string()))?;
    compactor::compact(host, options).await
}

#[derive(Clone)]
struct Replay {
    trigger: String,
    blocked: bool,
    effects: Rc<RefCell<Vec<&'static str>>>,
    entries: Rc<RefCell<Vec<&'static str>>>,
}

impl Replay {
    fn new(row: &Value) -> Self {
        let scenario = row.get("scenario").and_then(Value::as_str).unwrap_or_default();
        Self {
            trigger: match scenario {
                "below-pressure" => "pressure",
                "overflow" => "context-overflow",
                _ => "manual",
            }
            .into(),
            blocked: scenario == "blocked",
            effects: Rc::default(),
            entries: Rc::new(RefCell::new(vec!["user", "user"])),
        }
    }

    async fn play(&self) -> Result<Value, Box<dyn Error>> {
        let host = self.host()?;
        let result = if self.trigger == "context-overflow" {
            let inner = Rc::new(self.host()?);
            let host = host.with_callback("compact", move |_, _| overflow(inner.clone()));
            compactor::maintain(
                &host,
                serde_json::from_value(json!({
                    "trigger":"context-overflow","retries":0,"auto":true,"overflowLimit":1,"contextOverflow":true,
                }))?,
                &AbortSignal::default(),
            )
            .await
        } else {
            run(&host, &self.trigger).await
        };
        result.map_err(|error| error.to_string().into())
    }
    fn host(&self) -> Result<TokioHost, Box<dyn Error>> {
        let mut host = TokioHost::new()?;
        for name in [
            "surface",
            "measure",
            "budget",
            "pre",
            "prune",
            "lastTokens",
            "select",
            "start",
            "observe",
            "summary",
            "checkpoint",
            "commit",
            "completed",
            "post",
            "sameTurn",
            "allowOverflow",
            "completeOverflow",
        ] {
            let replay = self.clone();
            host = host.with_callback(name, move |data, _| ready(replay.effect(name, &data)));
        }
        Ok(host)
    }

    fn effect(&self, name: &str, data: &Value) -> Result<Value, HostError> {
        let mut effects = self.effects.borrow_mut();
        let mut entries = self.entries.borrow_mut();
        let overflow = self.trigger == "context-overflow";
        Ok(match name {
            "surface" => json!(entries.len()),
            "measure" => json!(382),
            "budget" => {
                effects.push("resolve");
                json!({"thresholdTokens":500})
            }
            "pre" => {
                effects.push("PreCompact");
                json!(!self.blocked)
            }
            "prune" => json!(0),
            "lastTokens" => json!(27),
            "select" => json!({"shadowedSeqs":[1],"estimatedNonCompactableTokens":27}),
            "start" => {
                entries.push("compaction-start");
                json!("fixture-compaction")
            }
            "observe" if overflow => {
                effects.push("compaction-start");
                Value::Null
            }
            "completed" if overflow => {
                effects.push("compaction-end");
                Value::Null
            }
            "observe" | "completed" => Value::Null,
            "summary" => {
                effects.extend(["resolve", "prepare", "stream"]);
                json!({"summary":"Keep the original goal.","provider":"fixture","model":"model"})
            }
            "checkpoint" => {
                assert!(data.as_str().is_some_and(|text| {
                    text.ends_with("<compacted-summary>\nKeep the original goal.\n</compacted-summary>")
                }));
                json!([355, 77])
            }
            "commit" => {
                entries.extend(["compaction-summary", "user", "compaction-end"]);
                Value::Null
            }
            "post" => {
                effects.push("PostCompact");
                Value::Null
            }
            "sameTurn" | "allowOverflow" => json!(true),
            "completeOverflow" => Value::Null,
            _ => {
                return Err(HostError::Callback(
                    json!({"message":format!("Unexpected callback {name}")}),
                ));
            }
        })
    }
}

fn field(value: &Value, key: &str) -> Value {
    value.get(key).cloned().unwrap_or_default()
}
