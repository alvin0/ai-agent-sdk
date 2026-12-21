use ai_agent_sdk::{
    TokioHost,
    core::{
        history::{
            content,
            replay::{Replacement, ReplayRow, project},
        },
        io::AbortSignal,
        memory::{dispatch_config, plan_compaction_replay, plan_history_tool_pairing},
        skill::{catalog_operations, discovery},
        skills::{CatalogDecision, SkillCatalogAdmission},
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, collections::HashSet, error::Error, future::ready, rc::Rc};

#[test]
fn replays_history_surface_and_rejects_duplicate_ids() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/history/m3-js-glue.json"))?;
    let entries = fixture
        .pointer("/snapshot/entries")
        .and_then(Value::as_array)
        .ok_or("entries")?;
    let rows = entries
        .iter()
        .map(|entry| {
            let replacement = entry.get("surfaceOp").filter(|op| op.is_object()).cloned();
            Ok(ReplayRow {
                seq: entry.get("seq").and_then(Value::as_f64).ok_or("sequence")?,
                message: entry.pointer("/event/message").is_some(),
                replacement: replacement.map(serde_json::from_value::<Replacement>).transpose()?,
            })
        })
        .collect::<Result<Vec<_>, Box<dyn Error>>>()?;
    let visible = project(&rows);
    let projected: Vec<_> = visible
        .iter()
        .filter_map(|position| entries.get(*position)?.get("seq"))
        .collect();
    assert_eq!(json!(projected), fixture.get("projected").cloned().ok_or("projection")?);
    check_duplicate(entries, &fixture)?;
    check_pairing(&fixture)
}

fn check_duplicate(entries: &[Value], fixture: &Value) -> Result<(), Box<dyn Error>> {
    let mut seen = HashSet::new();
    let mut claim = |kind: &str, id: &str| {
        if seen.insert((kind.to_owned(), id.to_owned())) {
            return Ok(());
        }
        Err(ai_agent_sdk::core::io::bridge::policy::Fault::new(
            "TypeError",
            format!("duplicate {kind} id '{id}'"),
        ))
    };
    for (position, row) in entries.iter().enumerate() {
        let message = row.pointer("/event/message").ok_or("message")?;
        content::validate_message(message, &format!("history entry {}", position + 1), &mut claim)?;
    }
    let duplicate = entries
        .first()
        .and_then(|row| row.pointer("/event/message"))
        .ok_or("first message")?;
    let error = content::validate_message(duplicate, "history entry 4", &mut claim)
        .err()
        .ok_or("duplicate unexpectedly accepted")?;
    assert_eq!(
        json!({"name": error.name, "message": error.message}),
        fixture.get("error").cloned().ok_or("error")?
    );
    Ok(())
}

fn check_pairing(fixture: &Value) -> Result<(), Box<dyn Error>> {
    let plan = plan_history_tool_pairing(&[1, 1, 0, 1, 0, 0, 0])?;
    let messages = fixture.get("input").and_then(Value::as_array).ok_or("messages")?;
    let mut normalized = Vec::new();
    for (position, message) in messages.iter().enumerate() {
        let id = message.get("id").and_then(Value::as_str).ok_or("id")?;
        normalized.push(id.to_owned());
        for &[row, slot] in plan.as_chunks::<2>().0 {
            if usize::try_from(row)? == position {
                let call = message
                    .get("content")
                    .and_then(|blocks| blocks.get(slot as usize))
                    .and_then(|block| block.get("id"))
                    .and_then(Value::as_str)
                    .ok_or("tool call")?;
                normalized.push(format!("synthetic-tool-result:{id}:{call}"));
            }
        }
    }
    assert_eq!(
        json!(normalized),
        fixture.get("normalized").cloned().ok_or("normalized")?
    );
    Ok(())
}

#[test]
fn replays_memory_limits_and_rewrite_windows() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/memory/m3-js-glue.json"))?;
    let options = fixture.get("options").ok_or("options")?;
    let limits = dispatch_config("limits", &Value::Null, &mut |_, payload| {
        let key = payload.get(0).and_then(Value::as_str).unwrap_or_default();
        Ok(options.get(key).cloned().unwrap_or_default())
    })
    .map_err(|error| error.to_string())?;
    for key in ["maxItems", "maxItemChars", "maxStoredChars"] {
        assert_eq!(
            limits.get(key).and_then(Value::as_f64),
            fixture
                .get("config")
                .and_then(|config| config.get(key))
                .and_then(Value::as_f64)
        );
    }
    check_windows(&fixture)
}

fn check_windows(fixture: &Value) -> Result<(), Box<dyn Error>> {
    let raw = fixture.get("raw").and_then(Value::as_array).ok_or("raw replay")?;
    let facts = raw
        .iter()
        .flat_map(|block| {
            let kind = block.get("type").and_then(Value::as_str) == Some("tool-call");
            let value = block
                .get(if kind { "arguments" } else { "text" })
                .and_then(Value::as_str)
                .unwrap_or_default();
            [
                f64::from(u8::from(kind)),
                f64::from(u32::try_from(value.encode_utf16().count()).unwrap_or_default()),
            ]
        })
        .collect::<Vec<_>>();
    let limits = |key| fixture.get(key).and_then(Value::as_f64).unwrap_or_default();
    let plan = plan_compaction_replay(limits("limit"), limits("remaining"), &facts)?;
    assert_eq!(plan.first().copied(), fixture.get("budget").and_then(Value::as_f64));
    let expected = fixture.get("replay").and_then(Value::as_array).ok_or("replay")?;
    for ((original, result), &[kind, head, _]) in raw
        .iter()
        .zip(expected)
        .zip(plan.get(1..).ok_or("windows")?.as_chunks::<3>().0)
    {
        let value = original.get("text").and_then(Value::as_str).unwrap_or_default();
        let width = result
            .get("text")
            .and_then(Value::as_str)
            .map(str::encode_utf16)
            .map(Iterator::count);
        match kind {
            1.0 => {
                let width = width.ok_or("text")?;
                assert_eq!(f64::from(u32::try_from(width)?), head);
                assert_eq!(
                    value.encode_utf16().take(width).collect::<Vec<_>>(),
                    result
                        .get("text")
                        .and_then(Value::as_str)
                        .ok_or("text")?
                        .encode_utf16()
                        .collect::<Vec<_>>()
                );
            }
            4.0 => assert_eq!(result.get("arguments").and_then(Value::as_str), Some("{}")),
            _ => assert_eq!(original, result),
        }
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn replays_catalog_callbacks_with_tokio_host() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/skill/m3-js-glue.json"))?;
    let calls = Rc::new(RefCell::new(Vec::new()));
    let legacy = calls.clone();
    let load = calls.clone();
    let host = TokioHost::new()?
        .with_callback("catalog.source", |_, _| ready(Ok(json!("legacy"))))
        .with_callback("catalog.legacy", move |_, _| {
            let mut admission = SkillCatalogAdmission::new(1024.0, 4_194_304.0, false);
            let mut calls = legacy.borrow_mut();
            calls.push("list".to_owned());
            assert_eq!(admission.preflight(0, true, true), CatalogDecision::Accept);
            assert_eq!(admission.commit(0, 100.0, true), CatalogDecision::Accept);
            if admission.preflight(0, true, true) == CatalogDecision::Duplicate {
                calls.push("duplicate-id".to_owned());
            }
            ready(Ok(Value::Null))
        })
        .with_callback("catalog.commit", |_, _| ready(Ok(Value::Null)))
        .with_callback("assertSignal", |_, _| ready(Ok(Value::Null)))
        .with_callback("needsDiscovery", |_, _| ready(Ok(json!(true))))
        .with_callback("discovered", |_, _| ready(Ok(json!(true))))
        .with_callback("select", |_, _| ready(Ok(Value::Null)))
        .with_callback("loadSkill", move |_, _| {
            load.borrow_mut().push("load:local".to_owned());
            ready(Ok(json!(true)))
        })
        .with_callback("sameRevision", |_, _| ready(Ok(json!(true))))
        .with_callback("activate", |_, _| ready(Ok(Value::Null)));
    let signal = AbortSignal::default();
    discovery::run(
        &host,
        serde_json::from_value(json!({"count": 1, "empty": false}))?,
        &signal,
    )
    .await
    .map_err(|error| error.to_string())?;
    catalog_operations::run(
        &host,
        serde_json::from_value(json!({"operation": "activate", "id": "local"}))?,
        &signal,
    )
    .await
    .map_err(|error| error.to_string())?;
    assert_eq!(json!(*calls.borrow()), fixture.get("calls").cloned().ok_or("calls")?);
    Ok(())
}
