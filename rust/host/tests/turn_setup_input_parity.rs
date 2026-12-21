use ai_agent_sdk::core::{
    mode::setup,
    model_limits::{ModelInputFact, model_input_plan},
    runtime::dispatch_policy,
};
use serde_json::{Value, json};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

fn rows<'a>(fixture: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    field(fixture, key).as_array().into_iter().flatten()
}

#[test]
fn turn_setup_matches_typescript() -> TestResult {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/deep-mode/turn-setup.json"))?;
    for row in rows(&fixture, "rows") {
        let input = field(row, "input");
        let options = field(input, "options");
        let mode = field(input, "mode");
        let plan = json!({"mode": mode, "deep": mode != "basic", "canAsk": field(input, "broker")});
        let mut output = serde_json::Map::new();
        let mut finalize = Value::Null;
        setup::setup(&plan, &mut |kind, value| {
            match kind {
                "optional" => {
                    let key = value.as_str().unwrap_or_default();
                    output.extend(options.get(key).map(|item| (key.to_owned(), item.clone())));
                }
                "system" => return Ok(field(options, "system").clone()),
                "assignSystem" => {
                    output.insert("system".to_owned(), value);
                }
                "bounds" => {
                    let configured = field(options, "bounds").get("finalizeSteps");
                    output.insert(
                        "bounds".to_owned(),
                        json!({
                            "maxSteps": field(input, "maxTurns"), "finalizeSteps": configured.unwrap_or(&value),
                        }),
                    );
                }
                "default" => {
                    let key = value.get(0).and_then(Value::as_str).unwrap_or_default();
                    output.extend(
                        options
                            .get(key)
                            .or_else(|| value.get(1))
                            .map(|value| (key.to_owned(), value.clone())),
                    );
                }
                "finalize" => finalize = value,
                _ => {}
            }
            Ok(Value::Null)
        })?;
        assert_eq!(&Value::Object(output), field(row, "output"));
        assert_eq!(&finalize, field(row, "finalize"));
    }
    Ok(())
}

#[test]
fn model_input_admission_matches_typescript() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/runtime/model-input.json"))?;
    for row in rows(&fixture, "rows") {
        let input = field(row, "input");
        let model = field(row, "model");
        let effective = input.get("inputModalities").or_else(|| model.get("inputModalities"));
        let unsupported = |kind| {
            u32::from(effective.and_then(Value::as_array).is_some_and(|modes| {
                !modes.contains(&json!(kind))
                    && rows(input, "messages")
                        .flat_map(|message| rows(message, "content"))
                        .any(|block| field(block, "type") == kind)
            }))
        };
        let policy = |key| match field(input, key).as_str() {
            None => 0,
            Some("strict") => 1,
            Some("project") => 2,
            _ => 3,
        };
        let plan = model_input_plan(|fact| {
            Ok::<_, std::convert::Infallible>(match fact {
                ModelInputFact::UnsupportedImage => unsupported("image"),
                ModelInputFact::UnsupportedDocument => unsupported("document"),
                ModelInputFact::ImagePolicy => policy("imagePolicy"),
                ModelInputFact::DocumentPolicy => policy("documentPolicy"),
            })
        })? as u32;
        assert_eq!(&json!(plan), field(row, "plan"));
        if plan >= 4 {
            let error = dispatch_policy("modelInputError", &json!(plan), &mut |_, _| {
                Ok(field(model, "id").clone())
            });
            assert_eq!(error.as_ref().err(), Some(field(row, "outcome")));
        }
    }
    Ok(())
}
