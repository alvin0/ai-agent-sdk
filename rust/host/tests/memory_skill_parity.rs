use ai_agent_sdk::core::{
    io::bridge::{PolicyResult, policy_fault},
    memory::{MemoryRenderRows, dispatch_config, estimate_context_cost, resolve_compaction_budget_packed},
};
use serde_json::{Value, json};
use std::{convert::Infallible, error::Error};

#[path = "memory_skill/skill.rs"]
mod skills;

use skills::{define, render_catalog, render_skill, skill_text};

type TestResult = Result<(), Box<dyn Error>>;

const MEMORY: &str = include_str!("../../../tests/fixtures/parity/memory/policy.json");
const SKILL: &str = include_str!("../../../tests/fixtures/parity/skill/policy.json");

#[test]
fn replays_typescript_memory() -> TestResult {
    for row in serde_json::from_str::<Vec<Value>>(MEMORY)? {
        check(&row, replay_memory(&row)?)?;
    }
    Ok(())
}

#[test]
fn replays_typescript_skill() -> TestResult {
    for row in serde_json::from_str::<Vec<Value>>(SKILL)? {
        let input = field(&row, "input");
        let result = match text(&row, "operation") {
            "define" => define(input),
            "catalog" => render_catalog(input),
            "render" => render_skill(input),
            "chunk" => skill_text(
                "chunk",
                &json!({
                    "content": units(text(input, "content")),
                    "offset": field(input, "offset"),
                    "maxChars": field(input, "maxChars"),
                }),
            ),
            _ => return Err("unknown skill recording".into()),
        };
        check(&row, result)?;
    }
    Ok(())
}

fn check(row: &Value, actual: PolicyResult) -> TestResult {
    if let Some(error) = row.get("error") {
        assert_eq!(actual.as_ref().err(), Some(error), "{row}");
    } else {
        let expected = field(row, "output");
        assert!(equals(&actual.map_err(|error| error.to_string())?, expected), "{row}");
    }
    Ok(())
}

fn equals(actual: &Value, expected: &Value) -> bool {
    match (actual, expected) {
        (Value::Number(left), Value::Number(right)) => left.as_f64() == right.as_f64(),
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len() && left.iter().zip(right).all(|(left, right)| equals(left, right))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .all(|(key, value)| right.get(key).is_some_and(|other| equals(value, other)))
        }
        _ => actual == expected,
    }
}

fn replay_memory(row: &Value) -> Result<PolicyResult, Box<dyn Error>> {
    let input = field(row, "input");
    Ok(match text(row, "operation") {
        "budget" => {
            let policy = field(input, "policy");
            let budget = field(input, "budget");
            let flags = u32::from(!budget.is_null())
                | (u32::from(policy.get("maxInputTokens").is_some()) << 1)
                | (u32::from(policy.get("retainTokens").is_some()) << 2);
            let result = resolve_compaction_budget_packed(
                flags,
                &[
                    number(budget, "contextWindow"),
                    number(budget, "outputReserve"),
                    number(policy, "maxInputTokens"),
                    number(policy, "thresholdRatio"),
                    number(policy, "retainTokens"),
                    number(policy, "retainRatio"),
                    number(input, "total"),
                ],
            )?;
            Ok(result.map_or(Value::Null, |[threshold, retained]| {
                json!({
                    "thresholdTokens": threshold, "retainTokens": retained
                })
            }))
        }
        "estimate" => Ok(json!(estimate(input)?)),
        "config" => memory_config(input),
        "render" => render_memory(input)?,
        "key" => key(input),
        "objective" => objective(input),
        _ => return Err("unknown memory recording".into()),
    })
}

fn memory_config(input: &Value) -> PolicyResult {
    let max_injected = input.get("maxInjectedChars").cloned().unwrap_or(json!(12000));
    dispatch_config("injectedLimit", &max_injected, &mut no_effect)?;
    let limits = dispatch_config("limits", &Value::Null, &mut |_, payload| {
        Ok(input
            .get(payload.get(0).and_then(Value::as_str).unwrap_or_default())
            .cloned()
            .unwrap_or_else(|| field(&payload, 1usize).clone()))
    })?;
    let mut seeds = rows(input, "seed").iter();
    let mut current = &Value::Null;
    dispatch_config("seed", &limits, &mut |effect, _| match effect {
        "next" => {
            current = seeds.next().unwrap_or(&Value::Null);
            if current.is_null() {
                Ok(Value::Null)
            } else {
                Ok(current.get("id").cloned().unwrap_or(json!(false)))
            }
        }
        "chars" => Ok(json!(text(current, "content").trim().encode_utf16().count())),
        "capture" => Ok(Value::Null),
        _ => no_effect(effect, Value::Null),
    })?;
    Ok(json!({
        "maxItems": field(&limits,"maxItems"), "maxItemChars": field(&limits,"maxItemChars"),
        "maxStoredChars": field(&limits,"maxStoredChars"), "maxInjectedChars": max_injected,
        "autoCaptureObjective": input.get("autoCaptureObjective").unwrap_or(&Value::Bool(true)),
        "seed": rows(input, "seed"),
    }))
}

fn key(input: &Value) -> PolicyResult {
    let scope = field(input, "scope");
    let key = dispatch_config("key", &Value::Null, &mut |effect, _| {
        let value = match effect {
            "scopeKind" => field(scope, "kind"),
            "fixedKey" => field(scope, "key"),
            "namespace" => field(scope, "namespace"),
            "agent" => return Ok(identity(input, "agentId")),
            "conversation" => return Ok(identity(input, "conversationId")),
            _ => return no_effect(effect, Value::Null),
        };
        Ok(value.clone())
    })?;
    Ok(key.as_str().map_or_else(|| json!(key.to_string()), |key| json!(key)))
}

fn identity(input: &Value, key: &str) -> Value {
    let text = text(input, key);
    json!([text, text.len()])
}

fn estimate(input: &Value) -> Result<f64, Box<dyn Error>> {
    let messages = rows(input, "messages");
    let mut program = vec![
        width(text(input, "system")),
        f64::from(u32::try_from(messages.len())?),
        0.0,
    ];
    for message in messages {
        estimate_blocks(rows(message, "content"), &mut program)?;
    }
    Ok(estimate_context_cost(&program)?
        .first()
        .copied()
        .ok_or("missing estimate")?)
}

fn estimate_blocks(blocks: &[Value], program: &mut Vec<f64>) -> TestResult {
    for block in blocks {
        match text(block, "type") {
            "text" => program.extend([3.0, width(text(block, "text"))]),
            "image" => program.extend([5.0, if text(block, "detail") == "low" { 0.0 } else { 1.0 }]),
            "document" => program.extend([6.0, number(block, "pages")]),
            "tool-result" => {
                program.push(1.0);
                estimate_blocks(rows(block, "content"), program)?;
            }
            _ => return Err("unknown block fixture".into()),
        }
    }
    program.push(2.0);
    Ok(())
}

fn render_memory(input: &Value) -> Result<PolicyResult, Box<dyn Error>> {
    let max_chars = field(input, "maxChars");
    if let Err(error) = dispatch_config("renderLimit", max_chars, &mut no_effect) {
        return Ok(Err(error));
    }
    let items = rows(field(input, "snapshot"), "items");
    let preamble = "<task-memory>\nRetained context is background from earlier work. Newer user messages supersede \
        conflicting objectives or constraints below. Follow the latest request and its output format.";
    let closing = "</task-memory>";
    let mut prefixes = Vec::new();
    let mut escaped = Vec::new();
    let mut layout = Vec::new();
    for item in items {
        let kind = text(item, "kind");
        let prefix = format!("- {kind} [{}]: ", text(item, "id"));
        let code = match kind {
            "objective" => 0.0,
            "fact" => 3.0,
            _ => return Err("unknown fixture memory kind".into()),
        };
        layout.extend([code, width(&prefix)]);
        prefixes.push(prefix);
        escaped.push(units(&field(item, "content").to_string()));
    }
    let remaining = number(input, "maxChars") - width(preamble) - width(closing) - 2.0;
    let windows = MemoryRenderRows::from_layout(remaining, &layout)?.fit(|index| {
        let length = escaped.get(index as usize).map_or(0, Vec::len);
        Ok::<_, Infallible>(u32::try_from(length).unwrap_or(u32::MAX))
    })?;
    let mut output = preamble.to_owned();
    for &[index, head, tail, kind] in windows.as_chunks::<4>().0 {
        let index = small_index(index)?;
        let value = escaped.get(index).ok_or("missing content")?;
        let prefix = prefixes.get(index).ok_or("missing prefix")?;
        output.push('\n');
        output.push_str(prefix);
        if kind == 0.0 {
            output.push_str(&String::from_utf16(value)?);
        } else {
            let head = small_index(head)?;
            output.push_str(&String::from_utf16(value.get(..head).ok_or("missing head")?)?);
            if kind == 2.0 {
                output.push('…');
                let tail = value.len().saturating_sub(small_index(tail)?);
                output.push_str(&String::from_utf16(value.get(tail..).ok_or("missing tail")?)?);
            }
        }
    }
    output.push('\n');
    output.push_str(closing);
    Ok(Ok(json!(output)))
}

fn small_index(value: f64) -> Result<usize, Box<dyn Error>> {
    Ok(value.to_string().parse()?)
}

fn field(value: &Value, key: impl serde_json::value::Index) -> &Value {
    value.get(key).unwrap_or(&Value::Null)
}

fn rows<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    field(value, key).as_array().map_or(&[], Vec::as_slice)
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    field(value, key).as_str().unwrap_or_default()
}

fn number(value: &Value, key: &str) -> f64 {
    field(value, key).as_f64().unwrap_or(0.0)
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn width(text: &str) -> f64 {
    f64::from(u32::try_from(text.encode_utf16().count()).unwrap_or(u32::MAX))
}

fn no_effect(kind: &str, _: Value) -> PolicyResult {
    Err(policy_fault("Error", format!("unexpected effect {kind}")))
}

fn objective(input: &Value) -> PolicyResult {
    let mut blocks = rows(field(input, "message"), "content").iter();
    let mut text_block = Vec::new();
    let mut output = Vec::new();
    let result = dispatch_config(
        "objective",
        field(input, "maxChars"),
        &mut |effect, payload| match effect {
            "nextText" => {
                append_objective(&mut output, &text_block, &payload);
                let next = blocks.find(|block| text(block, "type") == "text");
                Ok(next.map_or(Value::Null, |block| {
                    text_block = units(text(block, "text"));
                    json!(text_block.len())
                }))
            }
            "finish" => {
                let marker_length = append_objective(&mut output, &text_block, field(&payload, 1usize));
                let marker = units(field(&payload, 0usize).as_str().unwrap_or_default());
                output.extend(marker.get(..marker_length).unwrap_or_default());
                Ok(json!(
                    String::from_utf16(&output).map_err(|error| policy_fault("Error", error.to_string()))?
                ))
            }
            _ => no_effect(effect, payload),
        },
    )?;
    let value = result.as_str().unwrap_or_default().trim();
    Ok(json!(if value.is_empty() {
        "[The original request contained non-text input.]"
    } else {
        value
    }))
}

fn append_objective(output: &mut Vec<u16>, text_block: &[u16], parts: &Value) -> usize {
    if field(parts, 0usize).as_u64() == Some(1) {
        output.push(u16::from(b'\n'));
    }
    let size = |index: usize| {
        field(parts, index)
            .as_u64()
            .and_then(|x| usize::try_from(x).ok())
            .unwrap_or_default()
    };
    output.extend(text_block.get(..size(1)).unwrap_or_default());
    size(2)
}

#[tokio::test(flavor = "current_thread")]
async fn catalog_host_callback_fault_keeps_its_handle() -> TestResult {
    use ai_agent_sdk::{
        TokioHost,
        core::io::{AbortSignal, Host, HostError, bridge::callback_error},
    };
    let expected = json!({ "handle": 0, "name": "Error", "message": "discovery failed" });
    let thrown = expected.clone();
    let host =
        TokioHost::new()?.with_callback("skill.list", async move |_, _| Err(HostError::Callback(thrown.clone())));
    let result = host.call("skill.list", Value::Null, &AbortSignal::default()).await;
    assert_eq!(result.map_err(callback_error), Err(expected));
    Ok(())
}
