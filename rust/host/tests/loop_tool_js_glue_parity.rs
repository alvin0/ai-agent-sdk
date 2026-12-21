use ai_agent_sdk::{
    TokioHost,
    core::{
        agent_loop::content,
        io::{AbortSignal, bridge::policy::Fault},
        tool::{approval, definition, registry, result},
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[tokio::test(flavor = "current_thread")]
async fn approval_journal_and_admission_match_typescript() -> TestResult {
    let fixture: Value = fixture("tool/approval-glue.json")?;
    let order = Rc::new(RefCell::new(vec!["publish:saved:saved".to_owned()]));
    let saves = Rc::clone(&order);
    let decisions = Rc::clone(&order);
    let host = TokioHost::new()?
        .with_callback("savePending", async move |request, _| {
            let call = request.get("callId").and_then(Value::as_str).unwrap_or_default();
            saves.borrow_mut().push(format!("save:{call}"));
            Ok(Value::Null)
        })
        .with_callback("saveDecision", async move |payload, _| {
            let call = payload
                .get(0)
                .and_then(|request| request.get("callId"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            let decision = payload.get(1).and_then(Value::as_str).unwrap_or_default();
            decisions.borrow_mut().push(format!("decision:{call}:{decision}"));
            Ok(Value::Null)
        });
    let saved = approval::persist_with_host(&host, &AbortSignal::default(), json!({"callId": "saved"}), async {
        Ok(json!("allow"))
    })
    .await?;
    assert_eq!(fixture.get("savedOutcome"), Some(&saved));
    let reject = |fresh| approval::admit::<Fault>((fresh, 1), || Ok(false), || Ok(None), || Ok(1));
    let outcome = |result: Result<bool, approval::AdmissionError>| result.err().map(|error| error.to_string());
    assert_eq!(fixture.get("overflow"), Some(&json!(outcome(reject(true)?))));
    assert_eq!(fixture.get("stale"), Some(&json!(outcome(reject(false)?))));
    assert!(!approval::admit::<Fault>(
        (true, 1),
        || Ok(true),
        || Ok(None),
        || Ok(0)
    )??);
    assert_eq!(fixture.get("aborted"), Some(&json!("abort")));
    assert_eq!(fixture.get("cancelled"), Some(&json!("abort")));
    order.borrow_mut().push("publish:existing:existing".to_owned());
    assert_eq!(fixture.get("order"), Some(&json!(*order.borrow())));
    Ok(())
}

#[test]
fn tool_definition_and_registry_policies_match_typescript() -> TestResult {
    let definition_fixture: Value = fixture("tool/definition-glue.json")?;
    assert_eq!(
        definition_fixture.get("timeout").and_then(Value::as_f64),
        definition::timeout(3_000_000_000.0)
    );
    assert!(definition::timeout(0.0).is_none());
    assert!(!definition::positive_safe_integer(1.5));
    assert!(!result::text_definition(
        &json!({"text":" spaced ","bytes":8,"maxBytes":256})
    ));
    let rendered: Vec<_> = [
        json!({"kind": "undefined"}),
        json!({"kind": "string", "text": ""}),
        json!({"kind": "string", "text": "literal"}),
        json!({"kind": "json", "text": "{\n  \"a\": 1\n}"}),
    ]
    .iter()
    .map(result::render)
    .collect();
    assert_eq!(definition_fixture.get("rendered"), Some(&json!(rendered)));

    let catalog: Value = fixture("tool/registry-glue.json")?;
    let named = |kind: registry::RegistryError, name: &str| {
        let (prefix, suffix) = kind.message_parts();
        json!({"message": format!("{prefix}{name}{suffix}"), "code": kind.code()})
    };
    let errors = json!([
        named(registry::RegistryError::Duplicate, "first"),
        named(registry::RegistryError::UnknownFilter, "unknown"),
        {"message": result::registry_field(&json!({"name": "invalid", "field": "timeoutMs"})), "code": "INVALID_TOOL"},
    ]);
    assert_eq!(catalog.get("failures"), Some(&errors));
    let names = catalog
        .get("registrationOrder")
        .and_then(Value::as_array)
        .ok_or("registration order")?;
    let allow: Vec<_> = names
        .iter()
        .filter(|name| registry::exposed(false, Some(*name == "first")))
        .collect();
    let deny: Vec<_> = names
        .iter()
        .filter(|name| registry::exposed(*name == "first", None))
        .collect();
    assert_eq!(catalog.get("allow"), Some(&json!(allow)));
    assert_eq!(catalog.get("deny"), Some(&json!(deny)));
    Ok(())
}

#[test]
fn turn_content_decisions_match_typescript() -> TestResult {
    let fixture: Value = fixture("agent-loop/content-glue.json")?;
    let projected = fixture.get("projected").and_then(Value::as_array).ok_or("projection")?;
    let original = [
        json!({"type":"text", "text":"working"}),
        json!({"type":"tool-call", "id":"one", "name":"inspect", "arguments":"{}"}),
        json!({"type":"text", "text":"done", "phase":"final-answer"}),
    ];
    let blocks = classify(&original)?;
    assert_eq!(projected, &blocks);
    let text = content::dispatch("turnContentText", &json!(blocks.len()), &mut |kind, index| {
        Ok(at(&blocks, Some(&index))?.get(kind).cloned().unwrap_or_default())
    })?;
    assert_eq!(fixture.get("text"), Some(&text));
    let result = content::dispatch(
        "turnContentDedup",
        &json!(original.len()),
        &mut |kind, input| match kind {
            "seed" => Ok(json!([0])),
            "id" => Ok(json!(0)),
            "isStringCall" => Ok(json!(
                at(&original, Some(&input))?.get("type") == Some(&json!("tool-call"))
            )),
            _ => Err(Fault::new("Error", "Unexpected content deduplication effect")),
        },
    )?;
    let kept = result.get("kept").and_then(Value::as_array).ok_or("kept indices")?;
    let kept = kept
        .iter()
        .map(|index| at(&original, Some(index)))
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(fixture.get("dropped"), Some(&json!({"blocks":kept, "dropped":["one"]})));
    let image = content::dispatch("turnContentImage", &json!(1), &mut |_, _| Ok(json!("image")))?;
    assert_eq!(fixture.get("hasImage"), Some(&image));
    let retained = json!({
        "content": [{"type":"text","phase":"commentary","text":content::IMAGE_OMITTED_TEXT}],
        "omittedImages": 1,
    });
    assert_eq!(fixture.get("retained"), Some(&retained));
    Ok(())
}

fn classify(original: &[Value]) -> Result<Vec<Value>, Fault> {
    use ai_agent_sdk::core::agent_loop::content;

    let mut blocks = Vec::new();
    content::dispatch(
        "turnContentClassify",
        &json!({"length": original.len()}),
        &mut |kind, input| {
            let position = if kind == "phase" { input.get(0) } else { Some(&input) };
            let block = at(original, position)?;
            match kind {
                "type" => Ok(block.get("type").cloned().unwrap_or_default()),
                "unlabelled" => Ok(json!(block.get("phase").is_none())),
                "keep" => {
                    blocks.push(block.clone());
                    Ok(Value::Null)
                }
                "phase" => {
                    let mut block = block.as_object().cloned().unwrap_or_default();
                    block.insert("phase".to_owned(), input.get(1).cloned().unwrap_or_default());
                    blocks.push(Value::Object(block));
                    Ok(Value::Null)
                }
                _ => Err(Fault::new("Error", "Unexpected content classification effect")),
            }
        },
    )?;
    Ok(blocks)
}

fn at<'a>(blocks: &'a [Value], index: Option<&Value>) -> Result<&'a Value, Fault> {
    index
        .and_then(Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
        .and_then(|index| blocks.get(index))
        .ok_or_else(|| Fault::new("Error", "Invalid content index"))
}

fn fixture(relative: &str) -> Result<Value, Box<dyn std::error::Error>> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/parity");
    Ok(serde_json::from_str(&std::fs::read_to_string(root.join(relative))?)?)
}

#[test]
fn user_input_response_and_admission_match_typescript() -> TestResult {
    let fixture = fixture("agent-loop/user-input-glue.json")?;
    let questions = ["choice"];
    let valid = json!({"answers": {"choice": {"answers": ["First"]}}});
    let invalid = json!({"answers": {"choice": {"answers": [" "]}}});
    let extra = json!({"answers": {"choice": {"answers": ["First"]}, "extra": {"answers": ["Other"]}}});
    let problems = [Value::Null, invalid, extra, valid.clone()]
        .map(|response| ai_agent_sdk::core::mode::user_input::response_problem(&questions, &response));
    assert_eq!(fixture.get("problems"), Some(&json!(problems)));
    assert_eq!(fixture.get("response"), Some(&valid));
    let rejected = |duplicate| approval::admit::<Fault>((true, 1), || Ok(false), || Ok(duplicate), || Ok(1));
    let message = |error: Result<bool, approval::AdmissionError>| error.err().map(|error| error.message("user-input"));
    assert_eq!(fixture.get("overflow"), Some(&json!(message(rejected(None)?))));
    assert_eq!(
        fixture.get("duplicate"),
        Some(&json!(message(rejected(Some("wait".to_owned()))?)))
    );
    Ok(())
}

#[test]
fn nested_grant_limits_and_sections_match_typescript() -> TestResult {
    use ai_agent_sdk::core::tool::grant;

    let fixture = fixture("tool/nested-grant-glue.json")?;
    let ids = [
        grant::section_id("program".chars().map(u32::from)),
        grant::section_id("x🚀".chars().map(u32::from)),
        grant::section_id([0xd800]),
    ];
    assert_eq!(fixture.get("sections"), Some(&json!(ids)));
    let rows = fixture.get("list").and_then(Value::as_array).ok_or("grant list")?;
    for row in rows {
        let maximum = row.get("maxCalls").and_then(Value::as_f64).ok_or("call limit")?;
        assert!(grant::valid_call_limit(maximum, 1_000.0));
        if let Some(exposure) = row.get("exposure").and_then(Value::as_str) {
            assert!(grant::valid_exposure(exposure));
        }
    }
    assert!(!grant::valid_call_limit(0.0, 1_000.0));
    assert!(!grant::valid_exposure("hidden"));
    Ok(())
}
