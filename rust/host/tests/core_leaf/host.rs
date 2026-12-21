use ai_agent_sdk::core::io::bridge::policy::Fault;
use serde_json::{Value, json};

pub(super) fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

pub(super) fn items(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

pub(super) fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn at(value: &Value, index: usize) -> &Value {
    value.get(index).unwrap_or(&Value::Null)
}

fn unsupported(kind: &str) -> Fault {
    Fault::new("Error", format!("Unsupported fixture effect {kind}"))
}

#[derive(Default)]
pub(super) struct Arena(Vec<Value>);

impl Arena {
    pub(super) fn put(&mut self, value: Value) -> Value {
        let id = self.0.len();
        self.0.push(value);
        json!(id)
    }

    fn index(handle: &Value) -> usize {
        handle
            .as_u64()
            .and_then(|id| usize::try_from(id).ok())
            .unwrap_or(usize::MAX)
    }

    pub(super) fn take(&self, handle: &Value) -> &Value {
        self.0.get(Self::index(handle)).unwrap_or(&Value::Null)
    }

    pub(super) fn message_effect(&mut self, kind: &str, payload: &Value) -> Result<Value, Fault> {
        let value = self.take(payload);
        Ok(match kind {
            "elements" => {
                let values = items(value).to_vec();
                json!(values.into_iter().map(|value| self.put(value)).collect::<Vec<_>>())
            }
            "array" => self.put(json!(items(payload).iter().map(|id| self.take(id)).collect::<Vec<_>>())),
            "tag" => field(self.take(at(payload, 0)), text(at(payload, 1))).clone(),
            "field" => self.put(field(self.take(at(payload, 0)), text(at(payload, 1))).clone()),
            "optionalString" => {
                if value.is_null() {
                    Value::Null
                } else {
                    json!(js_string(value))
                }
            }
            "string" => json!(js_string(value)),
            "shape" => self.put(payload.clone()),
            "freeze" => payload.clone(),
            "patch" => {
                let mut base = self.take(at(payload, 0)).as_object().cloned().unwrap_or_default();
                let fields = at(payload, 1).as_object().into_iter().flat_map(|fields| fields.iter());
                base.extend(fields.map(|(key, value)| (key.clone(), self.field_value(value))));
                self.put(Value::Object(base))
            }
            _ => return Err(unsupported(kind)),
        })
    }

    fn field_value(&self, value: &Value) -> Value {
        if value.is_number() {
            self.take(value).clone()
        } else {
            value.clone()
        }
    }

    pub(super) fn error_effect(&mut self, kind: &str, payload: &Value) -> Result<Value, Fault> {
        let value = self.take(payload);
        Ok(match kind {
            "record" => json!(value.is_object()),
            "isError" | "errorType" | "isSdkError" => json!(false),
            "string" => json!(js_string(value)),
            "unknownMessage" => field(value, "message")
                .as_str()
                .map_or_else(|| json!(js_string(value)), |v| json!(v)),
            "own" => {
                let value = self.take(at(payload, 0)).get(text(at(payload, 1))).cloned();
                match value {
                    Some(value) if value.is_object() || value.is_array() => json!({ "ref": self.put(value) }),
                    Some(value) => json!({ "value": value }),
                    None => Value::Null,
                }
            }
            _ => return Err(unsupported(kind)),
        })
    }

    pub(super) fn block<'a>(&'a self, payload: &'a Value) -> &'a Value {
        if let Some(handle) = payload.get("ref") {
            self.take(handle)
        } else {
            field(payload, "block")
        }
    }

    pub(super) fn stream_effect(&mut self, effect: &str, payload: &Value, chunk: &Value) -> Result<Value, Fault> {
        Ok(match effect {
            "chunk" => {
                let name = text(payload);
                match name {
                    "index" => {
                        let value = field(chunk, name);
                        self.0
                            .iter()
                            .position(|seen| seen == value)
                            .map_or_else(|| self.put(value.clone()), |id| json!(id))
                    }
                    "block" | "reason" | "replayState" | "usage" => {
                        chunk.get(name).cloned().map_or(Value::Null, |value| self.put(value))
                    }
                    "blockTypeFromPayload" => field(field(chunk, "block"), "type").clone(),
                    "nameLength" => json!(text(field(chunk, "name")).len()),
                    _ => field(chunk, name).clone(),
                }
            }
            "indexString" => json!(js_string(self.take(payload))),
            "finishTag" => field(self.take(payload), "kind").clone(),
            "replayLength" => self
                .take(payload)
                .get("blocks")
                .map_or(Value::Null, |v| json!(items(v).len())),
            "blockTag" => field(self.block(payload), "type").clone(),
            "blockText" => field(self.block(payload), "text").clone(),
            _ => return Err(unsupported(effect)),
        })
    }
}

fn js_string(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Object(_) => "[object Object]".into(),
        _ => value.to_string(),
    }
}

pub(super) struct EntryCursor<'a> {
    batch: &'a Value,
    vectors: &'a [Value],
    next_vector: usize,
    next_value: usize,
}

impl<'a> EntryCursor<'a> {
    pub(super) fn new(batch: &'a Value, vectors: &'a [Value]) -> Self {
        Self {
            batch,
            vectors,
            next_vector: 0,
            next_value: 0,
        }
    }

    pub(super) fn effect(&mut self, effect: &str, payload: &Value) -> Result<Value, Fault> {
        let vector = self
            .vectors
            .get(self.next_vector.saturating_sub(1))
            .unwrap_or(&Value::Null);
        let values = field(vector, "values");
        let expected = items(field(self.batch, "items"));
        Ok(match effect {
            "route" => json!({ "provider": field(self.batch, "provider"), "model": field(self.batch, "model") }),
            "dimensions" => field(self.batch, "dimensions").clone(),
            "dimensionText" => json!(js_string(field(self.batch, "dimensions"))),
            "rejectTruncation" => json!(field(self.batch, "truncation") == "reject"),
            "expectedIndexes" => json!(expected.iter().map(|item| field(item, "index")).collect::<Vec<_>>()),
            "itemCount" => json!(expected.len()),
            "itemCountText" => json!(expected.len().to_string()),
            "vectorCount" => json!(self.vectors.len()),
            "vectorCountText" => json!(self.vectors.len().to_string()),
            "startVectors" => {
                self.next_vector = 0;
                Value::Null
            }
            "nextVector" => {
                self.next_vector += 1;
                json!(self.next_vector <= self.vectors.len())
            }
            "vectorIndex" => field(vector, "index").clone(),
            "vectorIndexAt" => self
                .vectors
                .get(Arena::index(payload))
                .and_then(|v| v.get("index"))
                .cloned()
                .unwrap_or_default(),
            "arrayValues" => json!(values.is_array()),
            "finiteValues" => json!(items(values).iter().all(|v| v.as_f64().is_some_and(f64::is_finite))),
            "startValues" => {
                self.next_value = 0;
                Value::Null
            }
            "nextValue" => {
                self.next_value += 1;
                json!(self.next_value <= items(values).len())
            }
            "value" => at(values, self.next_value.saturating_sub(1)).clone(),
            "width" => json!(items(values).len()),
            "widthText" => json!(items(values).len().to_string()),
            "truncated" => json!(field(vector, "truncated") == &Value::Bool(true)),
            "closeVectors" | "closeValues" => Value::Null,
            _ => return Err(unsupported(effect)),
        })
    }
}
