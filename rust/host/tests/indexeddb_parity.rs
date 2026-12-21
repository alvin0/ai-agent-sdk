use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, HostError},
        observability::companion::{dispatch, transact},
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, collections::BTreeMap, error::Error, rc::Rc};

type TestResult = Result<(), Box<dyn Error>>;

#[derive(Default)]
struct Database {
    usage: Value,
    events: BTreeMap<String, Value>,
    batches: BTreeMap<String, Value>,
    stage_id: String,
    items: Vec<Value>,
    next: usize,
}

fn field<'a>(input: &'a Value, key: &str) -> &'a Value {
    input.get(key).unwrap_or(&Value::Null)
}

fn text<'a>(input: &'a Value, key: &str) -> &'a str {
    field(input, key).as_str().unwrap_or_default()
}

fn array(input: &Value) -> &[Value] {
    input.as_array().map_or(&[], Vec::as_slice)
}

fn policy(operation: &str, input: &Value) -> Value {
    dispatch(operation, input, &mut |_, _| Ok(Value::Null)).unwrap_or_default()
}

impl Database {
    fn effect(&mut self, name: &str, input: Value) -> Result<Value, HostError> {
        Ok(match name {
            "readStage" => json!({ "sameId": self.events.get(&self.stage_id), "usage": self.usage }),
            "readUsage" => self.usage.clone(),
            "readBatch" => self
                .batches
                .get(input.as_str().unwrap_or_default())
                .cloned()
                .unwrap_or_default(),
            "readEvent" => self
                .events
                .get(input.as_str().unwrap_or_default())
                .cloned()
                .unwrap_or_default(),
            "evict" => self.evict(&input),
            "putStage" => {
                let event = field(&input, "event");
                self.events.insert(text(event, "eventId").to_owned(), event.clone());
                self.usage = field(&input, "usage").clone();
                Value::Null
            }
            "submitted" => json!(self.items.iter().map(|item| field(item, "eventId")).collect::<Vec<_>>()),
            "nextIdentity" => {
                let identity = self.items.get(self.next).map(|item| policy("browser.identity", item));
                self.next += 1;
                identity.unwrap_or_default()
            }
            "putBatch" => self.put_batch(input),
            "commitAck" => {
                self.batches.remove(text(&input, "batchId"));
                self.usage = field(&input, "usage").clone();
                Value::Null
            }
            "deleteEvent" => {
                self.events
                    .retain(|_, event| input.get(0) != event.get("runId") || input.get(1) != event.get("sequence"));
                Value::Null
            }
            "reject" if input == "quota" => return Err(HostError::Other("quota".into())),
            _ => {
                return Err(HostError::Other(format!(
                    "unexpected IndexedDB effect {name} ({input})"
                )));
            }
        })
    }

    fn put_batch(&mut self, batch: Value) -> Value {
        let id = text(&batch, "batchId").to_owned();
        for key in array(field(&batch, "eventIds")).iter().filter_map(Value::as_str) {
            if let Some(fields) = self.events.get_mut(key).and_then(Value::as_object_mut) {
                fields.insert("batchId".into(), json!(id));
            }
        }
        self.batches.insert(id, batch);
        Value::Null
    }

    fn evict(&mut self, usage: &Value) -> Value {
        for priority in ["verbose", "normal"] {
            let eligible = self.events.values().find(|event| text(event, "priority") == priority);
            let Some(eligible) = eligible else { continue };
            let key = text(eligible, "eventId").to_owned();
            let Some(event) = self.events.remove(&key) else {
                continue;
            };
            self.update_evicted_batch(&event);
            return policy(
                "browser.evictionUsage",
                &json!({ "usage": usage, "bytes": field(&event, "bytes") }),
            );
        }
        usage.clone()
    }

    fn update_evicted_batch(&mut self, event: &Value) {
        let id = text(event, "batchId");
        let Some(batch) = self.batches.get_mut(id).and_then(Value::as_object_mut) else {
            return;
        };
        let remaining = policy(
            "browser.evictEvent",
            &json!({
                "eventIds": batch.get("eventIds"), "eventId": field(event, "eventId"),
            }),
        );
        if array(&remaining).is_empty() {
            self.batches.remove(id);
        } else {
            batch.insert("eventIds".into(), remaining);
        }
    }
}

#[tokio::test(flavor = "current_thread")]
async fn indexeddb_transactions_match_typescript() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/observability-companions/indexeddb.json"
    ))?;
    let database = Rc::new(RefCell::new(Database::default()));
    let host = host(&database)?;
    let signal = AbortSignal::default();
    for (step, expected) in array(field(&fixture, "steps"))
        .iter()
        .zip(array(field(&fixture, "expected")))
    {
        let result = apply(&host, &database, &signal, (step, &fixture)).await?;
        let db = database.borrow();
        assert_eq!(result, *field(expected, "reply"));
        assert_eq!(json!(db.events.keys().collect::<Vec<_>>()), *field(expected, "events"));
        assert_eq!(
            json!(db.batches.keys().collect::<Vec<_>>()),
            *field(expected, "batches")
        );
        let stats = field(expected, "stats");
        for key in ["eventCount", "totalBytes"] {
            assert_eq!(field(&db.usage, key).as_f64(), field(stats, key).as_f64());
        }
        assert_eq!(json!(db.batches.len()), *field(stats, "batchCount"));
    }
    Ok(())
}

fn host(database: &Rc<RefCell<Database>>) -> Result<TokioHost, HostError> {
    let mut host = TokioHost::new()?;
    let effects = [
        "readStage",
        "readUsage",
        "readBatch",
        "readEvent",
        "evict",
        "putStage",
        "submitted",
        "nextIdentity",
        "putBatch",
        "commitAck",
        "deleteEvent",
        "reject",
    ];
    for name in effects {
        let database = Rc::clone(database);
        host = host.with_callback(name, async move |input, _| database.borrow_mut().effect(name, input));
    }
    Ok(host)
}

async fn apply(
    host: &TokioHost,
    database: &Rc<RefCell<Database>>,
    signal: &AbortSignal,
    (step, fixture): (&Value, &Value),
) -> Result<Value, Box<dyn Error>> {
    let events = field(fixture, "events");
    let value = step.get(1).ok_or("step value missing")?;
    match step.get(0).and_then(Value::as_str) {
        Some("stage") => match stage(host, database, signal, item(events, value)?).await {
            Ok(value) => Ok(value),
            Err(HostError::Other(message)) if message == "quota" => Ok(json!({
                "code": "OBSERVABILITY_BROWSER_QUOTA",
                "message": "browser observation capacity contains only protected critical events",
            })),
            Err(error) => Err(error.into()),
        },
        Some("export") => {
            let selected = array(step.get(2).ok_or("missing batch indexes")?)
                .iter()
                .map(|index| item(events, index).cloned())
                .collect::<Result<Vec<_>, _>>()?;
            for item in &selected {
                stage(host, database, signal, item).await?;
            }
            database.borrow_mut().items = selected;
            database.borrow_mut().next = 0;
            let batch = json!({ "batchId": value, "createdAt": field(fixture, "createdAt") });
            transact("browser.assign", host, &batch, signal).await?;
            Ok(json!({ "batchId": value, "accepted": true, "retryable": false }))
        }
        Some("ack") => Ok(transact("browser.ack", host, value, signal).await?),
        _ => Err("invalid fixture step".into()),
    }
}

async fn stage(
    host: &TokioHost,
    database: &Rc<RefCell<Database>>,
    signal: &AbortSignal,
    item: &Value,
) -> Result<Value, HostError> {
    let identity = policy("browser.identity", item);
    database.borrow_mut().stage_id = text(&identity, "id").to_owned();
    let stage = json!({
        "identity": identity, "payloadJson": item.to_string(), "maxEvents": 2, "maxBytes": 67_108_864,
    });
    transact("browser.stage", host, &stage, signal).await
}

fn item<'a>(events: &'a Value, index: &Value) -> Result<&'a Value, Box<dyn Error>> {
    let index = usize::try_from(index.as_u64().ok_or("invalid event index")?)?;
    events.get(index).ok_or_else(|| "missing event".into())
}

#[test]
fn indexeddb_schema_matches_typescript() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/observability-companions/indexeddb-open.json"
    ))?;
    let ready = array(&fixture)
        .iter()
        .find(|case| field(case, "mode") == "ready")
        .ok_or("IndexedDB fixture must contain a successful open")?;
    assert_eq!(
        policy("browser.schemaVersion", &Value::Null),
        field(ready, "args").get(1).cloned().ok_or("missing schema version")?,
    );
    assert_eq!(policy("browser.schema", &Value::Null), *field(ready, "schema"));
    Ok(())
}

#[test]
fn indexeddb_name_preserves_typescript_utf16() -> TestResult {
    use ai_agent_sdk::core::observation;

    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/observability-companions/indexeddb-name-utf16.json"
    ))?;
    let outcome = observation::binding("browser.databaseName", text(&fixture, "inputJson"), |_, _| {
        Err("unexpected callback validating an IndexedDB name".into())
    })?;
    assert_eq!(outcome, format!("{{\"value\":{}}}", text(&fixture, "nameJson")));
    Ok(())
}
