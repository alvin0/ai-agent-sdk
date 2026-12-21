use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, HostError},
        skill::catalog_operations,
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, error::Error, future::ready, rc::Rc};

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_catalog_lookups() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/skill/catalog-operations.json"
    ))?;
    let operations = field(&fixture, "operations").as_array().ok_or("operations")?;
    let rows = field(&fixture, "rows").as_array().ok_or("rows")?;
    let mut replay = Replay {
        revision: field(field(&fixture, "candidate"), "description").clone(),
        ..Replay::default()
    };
    for (operation, expected) in operations.iter().zip(rows) {
        assert_eq!(replay.play(operation).await?, *expected, "{operation}");
    }
    Ok(())
}

#[derive(Clone, Default)]
struct Replay {
    revision: Value,
    active: bool,
    discovered: bool,
    effects: Vec<Value>,
    output: Value,
}

impl Replay {
    async fn play(&mut self, step: &Value) -> Result<Value, Box<dyn Error>> {
        self.effects.clear();
        self.output = Value::Null;
        let op = step.get(0).and_then(Value::as_str).unwrap_or_default();
        if op == "change" {
            self.revision = json!("Changed");
        } else if op == "discover" {
            self.discover();
            self.active = false;
            self.output = json!([["remote", self.revision]]);
        } else {
            let context = Context {
                id: step.get(1).cloned().unwrap_or_default(),
                path: step.get(2).cloned().unwrap_or_default(),
                replay: Rc::new(RefCell::new(self.clone())),
            };
            let host = context.host()?;
            let request = serde_json::from_value(json!({"operation":op,"id":context.id}))?;
            let result = catalog_operations::run(&host, request, &AbortSignal::default()).await;
            *self = context.replay.borrow().clone();
            if let Err(fault) = result {
                self.output = fault;
            }
        }
        Ok(json!({"result":self.output,"effects":self.effects,"active":self.active}))
    }

    fn discover(&mut self) {
        self.effects.push(json!("list"));
        self.discovered = true;
    }
}

#[derive(Clone)]
struct Context {
    id: Value,
    path: Value,
    replay: Rc<RefCell<Replay>>,
}

impl Context {
    fn host(&self) -> Result<TokioHost, Box<dyn Error>> {
        let mut host = TokioHost::new()?;
        for name in [
            "assertSignal",
            "needsDiscovery",
            "discovered",
            "discover",
            "entry",
            "loadLegacy",
            "loadRuntime",
            "resolveRuntime",
            "select",
            "loadSkill",
            "sameRevision",
            "activate",
            "validatePath",
            "isActivated",
            "resourceEntry",
            "loadedId",
            "advertised",
            "embedded",
            "readLegacy",
        ] {
            let context = self.clone();
            host = host.with_callback(name, move |_, _| ready(context.effect(name)));
        }
        Ok(host)
    }

    fn effect(&self, name: &str) -> Result<Value, HostError> {
        let mut replay = self.replay.borrow_mut();
        let value = match name {
            "assertSignal" | "select" | "validatePath" | "loadedId" => Value::Null,
            "needsDiscovery" | "sameRevision" => json!(true),
            "discovered" => json!(replay.discovered),
            "discover" => {
                replay.discover();
                Value::Null
            }
            "entry" => Value::Null,
            "loadLegacy" if self.id == "remote" => {
                replay.effects.push(json!("load"));
                replay.output = replay.revision.clone();
                Value::Null
            }
            "loadLegacy" => Value::Null,
            "loadSkill" => {
                replay.effects.push(json!("load"));
                json!(true)
            }
            "resolveRuntime" | "activate" => {
                replay.output = replay.revision.clone();
                replay.active |= name == "activate";
                Value::Null
            }
            "isActivated" => json!(replay.active),
            "resourceEntry" => json!({
                "hasDirect":false,"hasManifest":true,"hasLegacyReader":true,
                "runtime":false,"hasRuntimeReader":false,
            }),
            "advertised" => json!(self.path == "notes.md"),
            "embedded" => json!(false),
            "readLegacy" => {
                replay.effects.push(json!("read:notes.md"));
                replay.output = json!("remote notes");
                Value::Null
            }
            _ => {
                return Err(HostError::Callback(
                    json!({"message":format!("Unexpected callback {name}")}),
                ));
            }
        };
        Ok(value)
    }
}

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}
