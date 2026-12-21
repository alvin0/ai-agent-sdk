use ai_agent_sdk::core::composition::dispatch;
use serde_json::{Value, json};
use std::{error::Error, io};

#[derive(Default)]
struct Slots {
    values: Vec<Value>,
}

impl Slots {
    fn root(value: Value) -> Self {
        Self {
            values: vec![Value::Null, value],
        }
    }

    fn retain(&mut self, value: Option<Value>) -> Value {
        value.map_or_else(
            || json!(0),
            |value| {
                let slot = self.values.len();
                self.values.push(value);
                json!(slot)
            },
        )
    }

    fn get(&self, reference: Option<&Value>) -> &Value {
        reference
            .and_then(Value::as_u64)
            .and_then(|slot| usize::try_from(slot).ok())
            .and_then(|slot| self.values.get(slot))
            .unwrap_or(&Value::Null)
    }

    fn effect(&mut self, name: &str, input: Value) -> Result<Value, Value> {
        Ok(match name {
            "keys" => self
                .get(Some(&input))
                .as_object()
                .map_or(Value::Null, |value| json!(value.keys().collect::<Vec<_>>())),
            "read" => {
                let property = input.get(1).and_then(Value::as_str).unwrap_or_default();
                let value = self.get(input.get(0)).get(property).cloned();
                self.retain(value)
            }
            "readMany" => self.read_many(&input),
            "value" => self.get(Some(&input)).clone(),
            "type" => json!(value_kind(self.get(Some(&input)))),
            "method" => self.method(&input)?,
            "literal" => self.retain(Some(input)),
            "record" => {
                let record = input
                    .as_object()
                    .into_iter()
                    .flat_map(|map| map.iter())
                    .map(|(key, reference)| (key.clone(), self.get(Some(reference)).clone()))
                    .collect();
                self.retain(Some(Value::Object(record)))
            }
            "array" => {
                let items = self.get(input.get(0)).as_array().cloned().unwrap_or_default();
                json!(
                    items
                        .into_iter()
                        .map(|item| self.retain(Some(item)))
                        .collect::<Vec<_>>()
                )
            }
            "arrayResult" => {
                let values = input
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|slot| self.get(Some(slot)).clone())
                    .collect();
                self.retain(Some(Value::Array(values)))
            }
            "length" => json!(self.get(Some(&input)).as_array().map_or(0, Vec::len)),
            "capture" => self.capture(&input),
            "object" => Value::Null,
            _ => return Err(json!({"name":"Error","message":format!("Unexpected effect {name}")})),
        })
    }

    fn method(&self, input: &Value) -> Result<Value, Value> {
        let method = input.get(1).and_then(Value::as_str).unwrap_or_default();
        let value = self.get(input.get(0)).get(method);
        if value == Some(&json!("fn")) || value.is_none() && input.get(2) != Some(&Value::Bool(true)) {
            return Ok(json!(0));
        }
        Err(json!({"name":"TypeError","message":format!("Runtime policy method '{method}' is invalid")}))
    }

    fn read_many(&mut self, input: &Value) -> Value {
        let keys = input
            .get(1)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str);
        let mut result = serde_json::Map::new();
        for key in keys {
            let value = self.get(input.get(0)).get(key).cloned();
            result.insert(key.to_owned(), self.retain(value));
        }
        Value::Object(result)
    }

    fn capture(&mut self, input: &Value) -> Value {
        match input.get(0).and_then(Value::as_str).unwrap_or_default() {
            "processors" | "redactors" | "nativeTools" => self.retain(Some(json!([]))),
            "session" => self.retain(Some(json!({}))),
            "legacy" => {
                let mut value = self.get(input.get(1)).clone();
                let id = value.get("id").cloned().unwrap_or_default();
                if let Some(value) = value.as_object_mut() {
                    value.entry("name").or_insert(id);
                }
                self.retain(Some(value))
            }
            _ => input.get(1).cloned().unwrap_or_else(|| json!(0)),
        }
    }
}

fn value_kind(value: &Value) -> &str {
    match value {
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        _ => "object",
    }
}

fn run(operation: &str, input: Value, context: Value) -> Result<Value, Value> {
    let present = !input.is_null();
    let mut slots = Slots::root(input);
    let reference = dispatch(
        operation,
        &json!({"present":present, "context":context}),
        &mut |name, input| slots.effect(name, input),
    )?;
    Ok(slots.get(Some(&reference)).clone())
}

#[test]
fn runtime_capture_options_match_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    let data: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/continuation.json"
    ))?;
    for row in data.get("captures").and_then(Value::as_array).into_iter().flatten() {
        let operation = match row.get("operation").and_then(Value::as_str) {
            Some("captureInvocation") => "invocationOptions",
            Some("captureSession") => "sessionOptions",
            Some("captureOwner") => "runtimeOptions",
            _ => return Err(io::Error::other("Unknown recorded operation").into()),
        };
        let result = run(operation, row.get("input").cloned().unwrap_or_default(), json!(false));
        assert_recorded(&result, row);
    }
    Ok(())
}

fn assert_recorded(actual: &Result<Value, Value>, row: &Value) {
    match actual {
        Ok(value) => assert_eq!(row.get("result"), Some(value)),
        Err(error) => assert_eq!(row.get("error"), Some(error)),
    }
}

#[test]
fn team_capture_matches_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/team-options.json"
    ))?;
    let alpha = json!({"name":"Alpha","agent":{}});
    let beta = json!({"name":"Beta","agent":{}});
    let input = json!({"id":"fixture-team","members":[alpha,beta]});
    let result = run("teamOptions", input, Value::Null).map_err(fault)?;
    let names: Vec<&Value> = result
        .get("members")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|member| member.get("name"))
        .collect();
    assert_eq!(Some(&json!(names)), fixture.get("names"));
    let duplicate = run(
        "teamOptions",
        json!({"id":"duplicate","members":[alpha,alpha]}),
        Value::Null,
    )
    .err();
    assert_eq!(
        duplicate.as_ref().and_then(|error| error.get("code")),
        fixture.pointer("/error/code")
    );
    assert_eq!(
        duplicate.as_ref().and_then(|error| error.get("first")),
        fixture.pointer("/error/conflict/firstIndex")
    );
    assert_eq!(
        duplicate.as_ref().and_then(|error| error.get("index")),
        fixture.pointer("/error/conflict/secondIndex")
    );
    Ok(())
}

#[test]
fn catalog_and_delivery_validation_match_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/delivery-options.json"
    ))?;
    let inputs = [Value::Null, json!({"refresh":"force"}), json!({"refresh":"invalid"})];
    for (input, expected) in inputs.into_iter().zip(array(&fixture, "refresh")) {
        let actual = run("catalogOptions", input, Value::Null);
        assert_value_or_error(&actual, expected);
    }
    let inputs = [
        json!({}),
        json!({"freshTtlMs":0,"staleTtlMs":5}),
        json!({"failureRetryMs":10,"maxFailureRetryMs":9}),
    ];
    for (input, expected) in inputs.into_iter().zip(array(&fixture, "catalog")) {
        let actual = dispatch("catalogPolicy", &Value::Null, &mut |_, field| {
            Ok(field
                .as_str()
                .and_then(|field| input.get(field))
                .cloned()
                .unwrap_or_default())
        });
        assert_value_or_error(&actual, expected);
    }
    for (options, expected) in [json!({}), json!({"maxItems":0}), json!({"maxBytes":1})]
        .into_iter()
        .zip(array(&fixture, "batch"))
    {
        let actual = dispatch("deliveryBatch", &Value::Null, &mut |kind, field| {
            Ok(if kind == "option" {
                field
                    .as_str()
                    .and_then(|field| options.get(field))
                    .cloned()
                    .unwrap_or_default()
            } else {
                json!([0, 0])
            })
        });
        let error = actual
            .err()
            .ok_or_else(|| io::Error::other("Unexpected batch success"))?;
        assert_eq!(error.get("message"), expected.get("message"));
    }
    for (names, expected) in [vec!["safe"], vec!["duplicate", "duplicate"], vec![" bad"]]
        .into_iter()
        .zip(array(&fixture, "processors"))
    {
        let result = component_ids(&names);
        let result = result.map(|ids| {
            ids.as_array()
                .map(|ids| ids.iter().map(|id| json!({"id":id})).collect::<Vec<_>>())
                .map_or(Value::Null, Value::Array)
        });
        assert_value_or_error(&result, expected);
    }
    Ok(())
}

fn component_ids(names: &[&str]) -> Result<Value, Value> {
    dispatch("observationExtensionIds", &json!("processor"), &mut |kind, index| {
        if kind == "entries" {
            return Ok(json!(names.len()));
        }
        let name = index
            .as_u64()
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| names.get(index));
        Ok(json!(name))
    })
}

fn assert_value_or_error(actual: &Result<Value, Value>, expected: &Value) {
    match actual {
        Ok(value) | Err(value) => assert_eq!(value, expected),
    }
}

fn array<'a>(object: &'a Value, field: &str) -> impl Iterator<Item = &'a Value> {
    object.get(field).and_then(Value::as_array).into_iter().flatten()
}

fn fault(error: Value) -> io::Error {
    io::Error::other(error.to_string())
}

#[test]
fn agent_binding_matches_recorded_validation_and_model_overrides() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/agent-definition.json"
    ))?;
    let changes = [
        json!({}),
        json!({"effort":2}),
        json!({"maxTokens":400,"commentary":"while-working","compaction":false}),
        json!({"unknown":true}),
    ];
    let baseline = json!({"id":"agent","model":{"provider":"fixture","id":"fixture-model"},"instructions":"Reply"});
    for (change, expected) in changes.into_iter().zip(array(&fixture, "definitions")) {
        let mut input = baseline.clone();
        if let Some(fields) = input.as_object_mut() {
            fields.extend(
                change
                    .as_object()
                    .into_iter()
                    .flatten()
                    .map(|(key, value)| (key.clone(), value.clone())),
            );
        }
        let mut slots = Slots::root(input);
        let result = dispatch(
            "agentBind",
            &json!({"present":true,"context":true}),
            &mut |name, input| {
                if name == "capture" && input.get(0) == Some(&json!("toolSources")) {
                    return Ok(slots.retain(Some(json!([]))));
                }
                slots.effect(name, input)
            },
        );
        match result {
            Ok(value) => {
                let bound = slots.get(Some(&value));
                assert_eq!(bound.get("model"), expected.get("model"));
                assert_eq!(bound.get("maxTokens"), expected.get("maxTokens"));
                assert_eq!(bound.get("toolSources"), expected.get("toolSources"));
                assert_eq!(bound.pointer("/legacy/id"), expected.get("id"));
                assert_eq!(bound.pointer("/legacy/instructions"), expected.get("instructions"));
            }
            Err(error) => assert_eq!(&error, expected),
        }
    }
    Ok(())
}

#[test]
fn agent_callbacks_match_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/agent-policy.json"
    ))?;
    let records = [
        (
            "usage",
            vec![
                json!({}),
                json!({"onMissing":"estimate","estimateTimeoutMs":5,"estimator":{"id":"est","estimate":"fn"}}),
                json!({"onMissing":"deny"}),
                json!({"estimateTimeoutMs":0}),
            ],
        ),
        (
            "interceptors",
            vec![
                json!([{"name":"fixture","before":"fn"}]),
                json!([{"name":" ","before":"fn"}]),
                json!([{"name":"invalid","around":true}]),
            ],
        ),
        (
            "sections",
            vec![
                json!([{"id":"fixture","resolve":"fn","retractionText":"gone"}]),
                json!([{"id":"bad","resolve":true}]),
            ],
        ),
    ];
    for (group, inputs) in records {
        for (input, expected) in inputs.into_iter().zip(array(&fixture, group)) {
            let actual = run("agentCallbacks", input, json!(group));
            assert_value_or_error(&actual, expected);
        }
    }
    Ok(())
}
