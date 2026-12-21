use ai_agent_sdk::core::{
    io::bridge::policy::Fault,
    memory::{MemoryCapacity, MemoryId, records},
};
use serde_json::{Value, json};
use std::{error::Error, io};

#[test]
fn replays_recorded_memory_storage() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/memory/storage.json"))?;
    let limits = get(&fixture, "limits");
    let mut host = Memory::new(limits, get(&fixture, "now").clone())?;
    let steps = get(&fixture, "operations").as_array().ok_or("operations")?;
    let expected = get(&fixture, "results").as_array().ok_or("results")?;
    for (step, expected) in steps.iter().zip(expected) {
        assert_eq!(host.play(step, limits)?, *expected, "{step}");
    }
    Ok(())
}

struct Memory {
    capacity: MemoryCapacity,
    items: Vec<Value>,
    seed: Value,
    item: Value,
    explicit: bool,
    now: Value,
    revision: u32,
    prior: Option<usize>,
    objective: Value,
    originals: Vec<Value>,
    restored: Vec<Value>,
}

impl Memory {
    fn new(limits: &Value, now: Value) -> Result<Self, Box<dyn Error>> {
        let capacity = MemoryCapacity::new(
            number(get(limits, "maxItems")),
            number(get(limits, "maxItemChars")),
            number(get(limits, "maxStoredChars")),
        )?;
        Ok(Self {
            capacity,
            items: Vec::new(),
            seed: Value::Null,
            item: Value::Null,
            explicit: false,
            now,
            revision: 0,
            prior: None,
            objective: Value::Null,
            originals: Vec::new(),
            restored: Vec::new(),
        })
    }

    fn play(&mut self, step: &Value, limits: &Value) -> Result<Value, Box<dyn Error>> {
        let data = step.get(1).unwrap_or(&Value::Null);
        self.item = Value::Null;
        let (operation, return_item) = match step.get(0).and_then(Value::as_str).unwrap_or_default() {
            "remember" => {
                self.seed = data.clone();
                ("memoryRecord", true)
            }
            "forget" => ("memoryForget", false),
            "capture" => {
                self.objective = data.clone();
                ("memoryCaptureObjective", true)
            }
            "rewrite" => {
                self.objective = step.get(2).cloned().unwrap_or_default();
                self.originals = data.as_array().cloned().unwrap_or_default();
                self.originals.reverse();
                ("memoryRewriteObjective", false)
            }
            "snapshot" => return Ok(self.snapshot()),
            "resume" => {
                self.resume(limits)?;
                return Ok(Value::Null);
            }
            _ => return Err("Unknown recording step".into()),
        };
        let args = if operation == "memoryForget" { data } else { limits };
        let result = records::dispatch(operation, args, &mut |effect, payload| self.effect(effect, &payload));
        Ok(match result {
            Ok(_) if return_item => self.item.clone(),
            Ok(value) => value,
            Err(fault) => json!({"name": fault.name, "message": fault.message}),
        })
    }

    fn snapshot(&self) -> Value {
        let mut snapshot = json!({ "version":1, "items": self.items });
        if self.explicit
            && let Some(snapshot) = snapshot.as_object_mut()
        {
            snapshot.insert("explicitOriginalObjective".into(), json!(true));
        }
        snapshot
    }

    fn resume(&mut self, limits: &Value) -> Result<(), Box<dyn Error>> {
        let mut next = Self::new(limits, self.now.clone())?;
        next.explicit = self.explicit;
        next.restored = self.items.iter().rev().cloned().collect();
        records::dispatch("memoryRestore", limits, &mut |effect, payload| {
            next.effect(effect, &payload)
        })
        .map_err(|fault| io::Error::other(fault.message))?;
        *self = next;
        Ok(())
    }

    fn effect(&mut self, effect: &str, payload: &Value) -> Result<Value, Fault> {
        let pair = |index| payload.get(index).unwrap_or(&Value::Null);
        Ok(match effect {
            "hasId" => json!(self.seed.get("id").is_some()),
            "id" | "idDisplay" | "selectedId" => get(&self.seed, "id").clone(),
            "kind" | "kindDisplay" | "selectedKindDisplay" | "readSelectedKind" => get(&self.seed, "kind").clone(),
            "content" | "createdAt" | "updatedAt" => get(&self.seed, effect).clone(),
            "trimContent" => json!(get(&self.seed, "content").as_str().unwrap_or_default().trim()),
            "nextId" => json!(self.capacity.next_id()),
            "revision" => json!(self.revision),
            "lookup" => self.lookup(payload),
            "capacity" => json!(
                self.capacity
                    .check(number(pair(0)), number(pair(1)), false)
                    .unwrap_or_else(|error| error.code())
            ),
            "restoreCapacity" => json!(
                self.capacity
                    .restore(-1.0, number(pair(0)), pair(1).as_str().unwrap_or_default())
                    .unwrap_or_else(|error| error.code())
            ),
            "now" => self.now.clone(),
            "canonicalDate" => payload.clone(),
            "freeze" => {
                self.item = payload.clone();
                if let Some(item) = self.item.as_object_mut() {
                    item.insert("kind".into(), get(&self.seed, "kind").clone());
                }
                Value::Null
            }
            "commit" | "publishRestored" => {
                self.publish(effect, payload)?;
                Value::Null
            }
            "remove" => {
                self.remove()?;
                Value::Null
            }
            "explicit" => {
                self.explicit = *payload == true;
                Value::Null
            }
            "marker" | "wasExplicit" => json!(self.explicit),
            "length" => json!(self.restored.len()),
            "next" => {
                self.seed = self.restored.pop().unwrap_or_default();
                json!(!self.seed.is_null())
            }
            "kinds" => json!(self.items.iter().map(|item| get(item, "kind")).collect::<Vec<_>>()),
            "objectiveText" => self.objective.clone(),
            "nextOriginal" => self.originals.pop().unwrap_or_default(),
            "useObjective" => {
                self.seed = payload.clone();
                Value::Null
            }
            _ => return Err(Fault::new("Error", format!("Unexpected effect '{effect}'"))),
        })
    }

    fn lookup(&mut self, id: &Value) -> Value {
        self.prior = self.items.iter().position(|item| get(item, "id") == id);
        self.prior
            .and_then(|index| self.items.get(index))
            .map_or(Value::Null, |item| {
                json!({
                    "width": width(item), "kind": get(item, "kind"), "content": get(item, "content"),
                    "createdAt": get(item, "createdAt"),
                })
            })
    }

    fn publish(&mut self, effect: &str, payload: &Value) -> Result<(), Fault> {
        if effect == "commit" {
            let [existing, next, id] = payload.as_array().map(Vec::as_slice).unwrap_or_default() else {
                return Err(Fault::new("Error", "invalid commit"));
            };
            let id = id.as_str().map_or(MemoryId::Generated(number(id)), MemoryId::Explicit);
            self.capacity
                .commit(*existing == true, number(next), id)
                .map_err(|error| Fault::new("Error", error.to_string()))?;
            self.revision += 1;
        }
        if let Some(prior) = self.prior.and_then(|prior| self.items.get_mut(prior)) {
            *prior = self.item.clone();
        } else {
            self.items.push(self.item.clone());
        }
        Ok(())
    }

    fn remove(&mut self) -> Result<(), Fault> {
        if let Some(index) = self.prior {
            let removed = self.items.remove(index);
            self.capacity
                .forget(f64::from(width(&removed)))
                .map_err(|error| Fault::new("Error", error.to_string()))?;
            self.revision += 1;
        }
        Ok(())
    }
}

fn get<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or_default()
}

fn width(item: &Value) -> u32 {
    u32::try_from(get(item, "content").as_str().unwrap_or_default().encode_utf16().count()).unwrap_or(u32::MAX)
}
