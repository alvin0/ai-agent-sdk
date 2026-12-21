use super::{Outcome, TextMode, fault, invalid, js_trim, malformed, string};
use crate::accounting::is_safe_integer;
use crate::decision::get;
use serde_json::{Map, Value};

pub(super) fn identifier(value: &Value, label: &str, response: bool, mode: TextMode) -> Result<(), Value> {
    if value
        .as_str()
        .is_some_and(|text| !js_trim(text).is_empty() && mode.lengths(text).0 <= 256)
    {
        return Ok(());
    }
    let code = if response {
        "MALFORMED_RESPONSE"
    } else {
        "INVALID_REQUEST"
    };
    Err(fault(code, format!("{label} must be a non-empty identifier")))
}

pub(super) fn object<'a>(value: &'a Value, label: &str, response: bool) -> Result<&'a Map<String, Value>, Value> {
    value.as_object().ok_or_else(|| {
        let code = if response {
            "MALFORMED_RESPONSE"
        } else {
            "INVALID_REQUEST"
        };
        fault(code, format!("{label} must be an object"))
    })
}

pub(super) fn bounded(value: &Value, min: f64, max: f64) -> bool {
    value
        .as_f64()
        .is_some_and(|n| is_safe_integer(n) && (min..=max).contains(&n))
}

fn description(value: &Value, label: &str) -> Result<(), Value> {
    if !value.is_string() && !value.is_array() {
        object(value, label, false)?;
    }
    Ok(())
}

fn array_index(key: &str) -> Option<u32> {
    let n = key.parse::<u32>().ok()?;
    (n < u32::MAX && n.to_string() == key).then_some(n)
}

pub(super) fn fields(object: &Map<String, Value>) -> Vec<(&String, &Value)> {
    let mut entries = object.iter().collect::<Vec<_>>();
    entries.sort_by_key(|(key, _)| array_index(key).unwrap_or(u32::MAX));
    entries
}

pub(super) fn validate_json(value: &Value, max_bytes: u64, text: TextMode) -> Outcome {
    fn visit(value: &Value, depth: usize, nodes: &mut usize) -> Result<(), Value> {
        *nodes += 1;
        if *nodes > 100_000 || depth > 64 {
            return Err(invalid("Decision JSON exceeds structural limits"));
        }
        match value {
            Value::Array(list) => {
                for entry in list {
                    visit(entry, depth + 1, nodes)?;
                }
            }
            Value::Object(map) => {
                for entry in map.values() {
                    visit(entry, depth + 1, nodes)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    visit(value, 0, &mut 0)?;
    if text.stringify(value).len() as u64 > max_bytes {
        return Err(invalid("Decision JSON exceeds byte limit"));
    }
    Ok(Value::Null)
}

pub(super) fn validate(value: &Value, text: TextMode) -> Outcome {
    if value
        .get("timeoutMs")
        .is_some_and(|timeout| !bounded(timeout, 1.0, 2_147_483_647.0))
    {
        return Err(invalid("Invalid decision timeout"));
    }
    description(get(value, "state"), "state")?;
    let questions = object(get(value, "questions"), "questions", false)?;
    if !(1..=1024).contains(&questions.len()) {
        return Err(invalid("Invalid decision question count"));
    }
    for (id, question) in fields(questions) {
        identifier(&Value::String(id.clone()), "Question id", false, text)?;
        validate_question(question, text)?;
    }
    check_capabilities(questions, get(value, "capabilities"))?;
    validate_json(
        &serde_json::json!({ "state": get(value, "state"), "questions": questions }),
        2_097_152,
        text,
    )
}

fn validate_question(question: &Value, text: TextMode) -> Result<(), Value> {
    object(question, "question", false)?;
    description(get(question, "instructions"), "instructions")?;
    match string(get(question, "type")) {
        "choice" => {
            let options = object(get(question, "options"), "options", false)?;
            if !(2..=4096).contains(&options.len()) {
                return Err(invalid("Invalid choice option count"));
            }
            for (name, detail) in fields(options) {
                identifier(&Value::String(name.clone()), "Option id", false, text)?;
                if !detail.is_null() {
                    description(detail, "Option description")?;
                }
            }
        }
        "score" => {
            let levels = get(question, "levels")
                .as_array()
                .filter(|v| (2..=4096).contains(&v.len()))
                .ok_or_else(|| invalid("Invalid score level count"))?;
            for level in levels {
                description(level, "Score level")?;
            }
        }
        "boolean" => validate_criteria(question.get("criteria"))?,
        _ => return Err(invalid("Unknown decision question type")),
    }
    Ok(())
}

fn validate_criteria(criteria: Option<&Value>) -> Result<(), Value> {
    let Some(criteria) = criteria else {
        return Ok(());
    };
    for (key, detail) in fields(object(criteria, "criteria", false)?) {
        if key != "true" && key != "false" {
            return Err(invalid("Unknown boolean criterion"));
        }
        description(detail, "Boolean criterion")?;
    }
    Ok(())
}

fn check_capabilities(questions: &Map<String, Value>, caps: &Value) -> Result<(), Value> {
    if questions.len() as f64 > get(caps, "maxQuestions").as_f64().unwrap_or(1024.0) {
        return Err(invalid("Invalid decision question count"));
    }
    for (_, question) in fields(questions) {
        if get(caps, "questionTypes")
            .as_array()
            .is_some_and(|list| !list.contains(get(question, "type")))
        {
            return Err(invalid("Unsupported decision question type"));
        }
        let (count, field, message) = match string(get(question, "type")) {
            "choice" => (
                get(question, "options").as_object().map_or(0, Map::len),
                "maxChoiceOptions",
                "Invalid choice option count",
            ),
            "score" => (
                get(question, "levels").as_array().map_or(0, Vec::len),
                "maxScoreLevels",
                "Invalid score level count",
            ),
            _ => continue,
        };
        if count as f64 > get(caps, field).as_f64().unwrap_or(4096.0) {
            return Err(invalid(message));
        }
    }
    Ok(())
}

pub(super) fn metadata(info: &Value, text: TextMode) -> Outcome {
    for (key, label) in [
        ("provider", "Model provider"),
        ("id", "Model id"),
        ("name", "Model name"),
    ] {
        identifier(&info[key], label, true, text)?;
    }
    if let Some(caps) = info.get("capabilities") {
        object(caps, "capabilities", true)?;
        for (key, min) in [
            ("maxChoiceOptions", 2.0),
            ("maxScoreLevels", 2.0),
            ("maxQuestions", 1.0),
        ] {
            if caps
                .get(key)
                .is_some_and(|limit| !bounded(limit, min, crate::accounting::MAX_SAFE_INTEGER))
            {
                return Err(malformed("Invalid decision capability limit"));
            }
        }
        if caps
            .get("questionTypes")
            .is_some_and(|types| !valid_question_types(types))
        {
            return Err(malformed("Invalid decision capability question types"));
        }
    }
    Ok(Value::Null)
}

fn valid_question_types(types: &Value) -> bool {
    types.as_array().is_some_and(|types| {
        types.iter().enumerate().all(|(i, kind)| {
            matches!(string(kind), "choice" | "score" | "boolean")
                && !types.iter().take(i).any(|previous| previous == kind)
        })
    })
}
