use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, HostError},
        permission::approval_policy,
        scheduling::{ScheduleMode, tool_schedule_action},
        tool::{self, Callback, arguments, result},
        tool_output::{json_write, schema::Verdict, schema_tree, tool_text_window},
    },
};
use serde_json::{Value, json};
use std::collections::HashMap;

type TestResult = Result<(), Box<dyn std::error::Error>>;
const FIXTURE: &str = include_str!("../../../tests/fixtures/parity/tool/typescript.json");
const VOCABULARY: &str = "type properties required additionalProperties items enum const minimum maximum \
    minLength maxLength minItems maxItems object array string number integer boolean null \
    $schema $id title description default examples $comment deprecated readOnly writeOnly";

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

fn rows<'a>(fixture: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    field(fixture, key).as_array().into_iter().flatten()
}

fn units(value: &Value) -> Option<Vec<u16>> {
    match value {
        Value::String(text) => Some(text.encode_utf16().collect()),
        Value::Object(_) => field(value, "utf16")
            .as_array()?
            .iter()
            .map(|unit| u16::try_from(unit.as_u64()?).ok())
            .collect(),
        _ => None,
    }
}

#[test]
fn arguments_and_diagnostic_offsets_match_typescript() -> TestResult {
    let fixture = serde_json::from_str(FIXTURE)?;
    for row in rows(&fixture, "arguments") {
        let source = units(field(row, "input")).ok_or("argument input")?;
        let result = field(row, "result");
        match arguments::inspect(&source) {
            arguments::Arguments::Empty => assert_eq!(result, &json!({"ok": true, "value": {}})),
            arguments::Arguments::Malformed { .. } => assert_eq!(field(result, "ok"), false),
            arguments::Arguments::Json { start, end } => {
                assert_eq!(field(result, "ok"), true);
                let text = String::from_utf16(source.get(start..end).ok_or("argument span")?)?;
                assert_argument_value(&text, &arguments::plan(&source), row, field(result, "value"))?;
            }
        }
    }
    for row in rows(&fixture, "offsets") {
        let source = units(field(row, "input")).ok_or("offset input")?;
        assert_eq!(json!(json_write::error_offset(&source)), field(row, "offset").clone());
    }
    Ok(())
}

fn assert_argument_value(text: &str, plan: &[u32], row: &Value, expected: &Value) -> TestResult {
    assert_eq!(plan.first(), Some(&1));
    if field(row, "negativeZero") == true || field(row, "infinite") == true {
        assert_eq!(plan.get(3), Some(&5));
        let value = text.parse::<f64>()?;
        assert_eq!(value.is_infinite(), field(row, "infinite") == true);
        assert!(value.is_sign_negative() || value.is_infinite());
    } else if expected.get("utf16").is_some() {
        assert_eq!(plan.get(3), Some(&4));
        assert_eq!(text, r#""\ud800""#);
    } else {
        assert_eq!(&serde_json::from_str::<Value>(text)?, expected);
    }
    Ok(())
}

#[test]
fn windows_match_typescript_including_isolated_utf16_units() -> TestResult {
    let fixture = serde_json::from_str(FIXTURE)?;
    for row in rows(&fixture, "windows") {
        let input = units(field(row, "input")).ok_or("window input")?;
        let budget = field(row, "budget").as_f64().ok_or("budget")?;
        let original = result::estimate_tokens(u32::try_from(input.len())?);
        let expected = field(row, "result");
        assert_eq!(json!(original), field(expected, "originalTokens").clone());
        let output = if let Some(window) = tool_text_window(&input, budget) {
            let head = input.get(..window.head_end as usize).ok_or("head")?;
            let tail = input.get(window.tail_start as usize..).ok_or("tail")?;
            head.iter()
                .copied()
                .chain(result::omission_marker(&(f64::from(original) - budget).to_string()).encode_utf16())
                .chain(tail.iter().copied())
                .collect()
        } else {
            input
        };
        assert_eq!(output, units(field(expected, "text")).ok_or("window output")?);
    }
    Ok(())
}

#[test]
fn schema_verdicts_match_typescript() -> TestResult {
    let fixture = serde_json::from_str(FIXTURE)?;
    for row in rows(&fixture, "schemas") {
        let mut strings = VOCABULARY
            .split_whitespace()
            .enumerate()
            .map(|(index, key)| Ok((key.encode_utf16().collect(), u32::try_from(index + 1)?)))
            .collect::<Result<HashMap<_, _>, std::num::TryFromIntError>>()?;
        let mut schema = vec![];
        let mut input = vec![];
        pack(field(row, "schema"), &mut strings, &mut schema)?;
        pack(field(row, "input"), &mut strings, &mut input)?;
        let actual = match schema_tree::validate(&schema, &input) {
            Verdict::Valid => "valid",
            Verdict::Invalid => "invalid",
            Verdict::Unsupported => "unsupported",
        };
        assert_eq!(field(row, "verdict"), actual);
    }
    Ok(())
}

fn token(strings: &mut HashMap<Vec<u16>, u32>, units: Vec<u16>) -> Result<f64, std::num::TryFromIntError> {
    let next = u32::try_from(strings.len() + 1)?;
    Ok(f64::from(*strings.entry(units).or_insert(next)))
}

fn pack(value: &Value, strings: &mut HashMap<Vec<u16>, u32>, words: &mut Vec<f64>) -> TestResult {
    if let Some(units) = units(value) {
        let len = u32::try_from(char::decode_utf16(units.iter().copied()).count())?;
        words.extend([4.0, token(strings, units)?, f64::from(len)]);
        return Ok(());
    }
    match value {
        Value::Null => words.push(0.0),
        Value::Bool(false) => words.push(1.0),
        Value::Bool(true) => words.push(2.0),
        Value::Number(number) => words.extend([3.0, number.as_f64().ok_or("number")?]),
        Value::Array(items) => {
            words.extend([5.0, f64::from(u32::try_from(items.len())?)]);
            for item in items {
                pack(item, strings, words)?;
            }
        }
        Value::Object(fields) => {
            words.extend([6.0, f64::from(u32::try_from(fields.len())?)]);
            for (key, value) in fields {
                words.push(token(strings, key.encode_utf16().collect())?);
                pack(value, strings, words)?;
            }
        }
        Value::String(_) => return Err("missing string encoding".into()),
    }
    Ok(())
}

#[test]
fn permission_scheduling_and_rendering_match_typescript() -> TestResult {
    let fixture = serde_json::from_str(FIXTURE)?;
    for row in rows(&fixture, "approvals") {
        let label = field(row, "input").as_str().ok_or("approval")?;
        assert_eq!(json!(approval_policy(label) as u32), field(row, "verdict").clone());
    }
    for row in rows(&fixture, "schedule") {
        let values = field(row, "input").as_array().ok_or("schedule values")?;
        let [mode, started, remaining, limit] = values.as_slice() else {
            return Err("schedule row".into());
        };
        let number = |value: &Value| value.as_f64().ok_or("schedule number");
        let mode = ScheduleMode::try_from(number(mode)?)?;
        let action = tool_schedule_action(mode, number(started)?, number(remaining)?, number(limit)?);
        assert_eq!(json!(action as u8), field(row, "action").clone());
    }
    for row in rows(&fixture, "render") {
        let input = match row.get("input") {
            None => json!({"kind": "undefined"}),
            Some(Value::String(text)) => json!({"kind": "string", "text": text}),
            Some(value) => json!({"kind": "json", "text": serde_json::to_string_pretty(value)?}),
        };
        assert_eq!(result::render(&input), field(row, "result").clone());
    }
    for row in rows(&fixture, "failures") {
        assert_eq!(
            result::failure(field(row, "message"), field(row, "code")),
            field(row, "result").clone()
        );
    }
    for row in rows(&fixture, "modes") {
        let parallel = tool::policy("parallel", field(row, "input")) == true;
        assert_eq!(field(row, "mode"), if parallel { "parallel" } else { "exclusive" });
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn callback_results_and_errors_cross_tokio_host() -> TestResult {
    let fixture = serde_json::from_str(FIXTURE)?;
    let denied = json!({"handle": 42, "name": "approval withdrawal"});
    let error = denied.clone();
    let host = TokioHost::new()?
        .with_callback("execute", async |value, _| Ok(result::render(&value)))
        .with_callback("approve", async move |_, _| Err(HostError::Callback(error.clone())));
    let signal = AbortSignal::default();
    for row in rows(&fixture, "render") {
        let Some(text) = field(row, "input").as_str() else {
            continue;
        };
        let output = tool::call(
            &host,
            &signal,
            Callback::Execute,
            json!({"kind": "string", "text": text}),
        )
        .await?;
        assert_eq!(output, field(row, "result").clone());
    }
    let withdrawal = tool::call(&host, &signal, Callback::Approve, Value::Null).await;
    assert!(matches!(withdrawal, Err(HostError::Callback(cause)) if cause == denied));
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn parallel_starts_and_commits_match_recording() -> TestResult {
    use ai_agent_sdk::core::tool::parallel;
    use std::{cell::RefCell, rc::Rc};

    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/tool/parallel.json"))?;
    let order = Rc::new(RefCell::new(vec!["prepare:1".to_owned()]));
    let starts = Rc::clone(&order);
    let preparations = Rc::clone(&order);
    let commits = Rc::clone(&order);
    let first = Rc::new(RefCell::new(1u64));
    let commit_base = Rc::clone(&first);
    let host = TokioHost::new()?
        .with_callback("start", async move |index, _| {
            starts
                .borrow_mut()
                .push(format!("start:{}", index.as_u64().unwrap_or_default() + 1));
            Ok(Value::Null)
        })
        .with_callback("prepare", async move |index, _| {
            let number = index.as_u64().unwrap_or_default() + 1;
            preparations.borrow_mut().push(format!("prepare:{number}"));
            Ok(json!(if number == 4 { 1 } else { 2 }))
        })
        .with_callback("commit", async move |index, _| {
            let number = index.as_u64().unwrap_or_default() + *commit_base.borrow();
            commits.borrow_mut().push(format!("result:{number}"));
            Ok(json!({"dispatched": true}))
        });
    let signal = AbortSignal::default();
    for (index, count) in [(0, 2), (2, 1), (3, 1), (4, 1)] {
        let phase = json!({"index": index, "total": 5, "limit": 2});
        if index != 3 {
            let segment = serde_json::from_value(phase)?;
            let outcome = parallel::fill(&host, &signal, segment).await?;
            assert_eq!(field(&outcome, "index"), index + count);
        } else {
            order.borrow_mut().push("start:4".to_owned());
        }
        *first.borrow_mut() = index + 1;
        parallel::commit(&host, &signal, u32::try_from(count)?).await?;
        if index == 3 {
            order.borrow_mut().push(format!("prepare:{}", index + count + 1));
        }
        if index == 0 {
            order.borrow_mut().push("prepare:3".to_owned());
        }
    }
    assert_eq!(json!(*order.borrow()), field(&fixture, "order").clone());
    Ok(())
}
