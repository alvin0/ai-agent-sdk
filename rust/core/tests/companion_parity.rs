use ai_agent_sdk_core::code_mode;
use serde::Deserialize;
use serde_json::Value;
use std::error::Error;

#[derive(Deserialize)]
struct Record {
    op: String,
    args: Vec<Value>,
    expected: Value,
}

#[derive(Deserialize)]
struct RawRecord {
    op: String,
    args: String,
    expected: Value,
}

fn replay(input: &str, invoke: impl Fn(&str, &[Value]) -> Result<Value, String>) -> Result<(), Box<dyn Error>> {
    for record in serde_json::from_str::<Vec<Record>>(input)? {
        let actual = invoke(&record.op, &record.args)?;
        assert_eq!(actual, record.expected, "{}", record.op);
    }
    Ok(())
}

#[test]
fn code_mode_typescript_parity() -> Result<(), Box<dyn Error>> {
    replay(
        include_str!("../../../tests/fixtures/parity/code-mode/portable.json"),
        code_mode::call,
    )
}

#[test]
fn code_mode_source_utf16_matches_javascript() -> Result<(), Box<dyn Error>> {
    let fixtures = include_str!("../../../tests/fixtures/parity/code-mode/source-utf16.json");
    for record in serde_json::from_str::<Vec<RawRecord>>(fixtures)? {
        let result = code_mode::call_json(&record.op, &record.args)?;
        assert_eq!(
            serde_json::from_str::<Value>(&result)?,
            record.expected,
            "{}",
            record.op
        );
    }
    Ok(())
}

#[test]
fn code_mode_preserves_utf16_across_callback() -> Result<(), Box<dyn Error>> {
    use ai_agent_sdk_core::io::bridge::SyncEffects;
    use serde_json::value::RawValue;

    #[derive(Deserialize)]
    struct OutputRecord {
        args: String,
        expected: String,
    }
    let record: OutputRecord = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/code-mode/output-utf16.json"
    ))?;
    let [run, limits, tools]: [Box<RawValue>; 3] = serde_json::from_str(&record.args)?;
    let sync = SyncEffects::from_dispatch(
        |_, _| Err("unexpected dispatch".into()),
        |_| Err("unexpected random".into()),
    );
    let mut task = code_mode::task(limits.get(), sync)?;
    let op = task.poll().ops.into_iter().next().ok_or("missing executor callback")?;
    task.complete_json_text(
        op.id,
        &format!(r#"{{"run":{},"toolsUsed":{}}}"#, run.get(), tools.get()),
    )?;
    assert_eq!(
        task.poll_json()?,
        format!(r#"{{"ops":[],"done":{{"Ok":{}}}}}"#, record.expected)
    );
    assert_eq!(code_mode::call_json("output", &record.args)?, record.expected);
    Ok(())
}

#[cfg(feature = "companion-a2a")]
#[test]
fn a2a_typescript_parity() -> Result<(), Box<dyn Error>> {
    replay(
        include_str!("../../../tests/fixtures/parity/a2a/portable.json"),
        ai_agent_sdk_core::a2a::call,
    )
}
