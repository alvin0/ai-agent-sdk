use super::*;
use serde_json::{Value, json};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn running_child() -> TestResult<Work> {
    let parent = Parent {
        id: crate::run_engine::EffectId(1),
        tool: ToolId(1),
        place: (1, 1),
        slot: serde_json::from_str("1")?,
        call: "parent".into(),
        max_result_bytes: None,
        calls: crate::run_engine::report::Ledger::new(None).tool_cap(),
    };
    let tool = GrantedTool {
        definition: Some(Definition {
            tool: ToolId(2),
            generation: 1,
        }),
        budget_exempt: false,
        config: Config {
            lifecycle: None,
            asks: None,
            callbacks: vec![],
            broker: false,
            checkpoint: false,
            legacy_errors: false,
            awaits_person: false,
            timeout: None,
        },
        output_schema: None,
    };
    let mut work = Work::new(2, BTreeMap::from([("lookup".into(), tool)]), Some(1), parent)?;
    let request = r#"{"name":"lookup","generation":{"tool":2,"generation":1},
        "plainArguments":true,"arguments":{"kind":"json","value":{}}}"#;
    let step: Value = serde_json::from_str(&work.call::<String>(serde_json::from_str(request)?)?)?;
    assert_eq!(step.get("kind"), Some(&json!("step")));
    Ok(work)
}

#[test]
fn open_child_is_charged_once_and_identified_at_shutdown() -> TestResult {
    let summary = running_child()?.finish();
    assert_eq!((summary.started, summary.charged), (1, 1));
    assert_eq!(summary.open.as_deref(), Some("parent:1"));
    Ok(())
}

#[test]
fn child_teardown_failure_survives_program_closure() -> TestResult {
    let mut work = running_child()?;
    let fault = serde_json::from_value(json!({
        "error":7,"failure":{"code":"TOOL_TEARDOWN_TIMEOUT","message":"still running"},"disposition":"fatal"
    }))?;
    let reply: Value = serde_json::from_str(&work.cut::<String>(Closed::Ended, Some(fault))?)?;
    assert_eq!(reply.get("message"), Some(&json!("the program has ended")));
    assert_eq!(
        work.ending().failure.as_ref().map(|f| f.code.as_str()),
        Some("TOOL_TEARDOWN_TIMEOUT")
    );
    let summary = work.finish();
    assert!(summary.open.is_none());
    assert_eq!(summary.fatal.map(|f| f.error), Some(7));
    Ok(())
}
