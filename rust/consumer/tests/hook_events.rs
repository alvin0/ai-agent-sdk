//! Every payload shares a fixture with the hook transports of 0.1.19.
use ai_agent_sdk::{
    CompactionTrigger, DenialSource, HookBatchItem, HookData, HookEnd, HookErrorInfo, HookInput, HookLoadReason,
    HookNotification, HookReason, HookSwitch, HookTask, HookTool, HttpHook, Message, ToolResult, load_hooks_settings,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
const URL: &str = "http://127.0.0.1:1/hooks";

fn input(data: HookData) -> HookInput {
    let mut event = HookInput::new(data);
    event.agent_id = Some("writer".into());
    event.agent_type = Some("editor".into());
    event.turn = Some(3);
    event.step = Some(4);
    event.conversation_id = Some("chat".into());
    event.run_id = Some("work".into());
    event
}

fn tool() -> HookTool {
    HookTool {
        tool_name: "read".into(),
        tool_call_id: "call".into(),
        parent_call_id: Some("program".into()),
        args: json!({"keepCase": 5}),
    }
}

fn denied() -> HookData {
    HookData::PermissionDenied {
        tool: tool(),
        reason: "blocked".into(),
        by: DenialSource::Approver,
    }
}

fn failure() -> HookErrorInfo {
    HookErrorInfo {
        code: Some("SERVER".into()),
        message: "failed".into(),
    }
}

fn events() -> Test<Vec<HookData>> {
    use HookData::*;
    // The standalone TypeScript fixture supplies no source metadata.
    let mut message = Message::user_text("ask", "ask");
    message.extra.remove("source");
    let mut events = vec![
        SessionStart {
            source: "resume".into(),
        },
        SessionEnd { reason: HookEnd::Reset },
        UserPromptSubmit {
            prompt: "ask".into(),
            message: Box::new(message),
        },
        PreToolUse {
            tool: tool(),
            raw_arguments: r#"{"keepCase":5}"#.into(),
        },
        PermissionRequest {
            tool: tool(),
            reason: Some("review".into()),
        },
        denied(),
        PostToolUse {
            tool: tool(),
            result: Box::new(ToolResult::success("ok")?),
            duration_ms: Some(std::time::Duration::from_millis(12)),
        },
        PostToolUseFailure {
            tool: tool(),
            error: failure(),
            duration_ms: Some(std::time::Duration::from_millis(16)),
            result: Box::new(ToolResult::failed("SERVER", "failed")?.with_content([])),
        },
        PostToolBatch {
            calls: vec![HookBatchItem {
                tool_name: "read".into(),
                tool_call_id: "call".into(),
                is_error: true,
            }],
        },
        Stop {
            last_assistant_message: "finished".into(),
            stop_hook_active: true,
            reason: HookReason::completed(),
        },
        StopFailure {
            error: failure(),
            reason: HookReason::error("SERVER", "failed"),
        },
    ];
    events.extend(maintenance_events());
    Ok(events)
}

fn maintenance_events() -> Vec<HookData> {
    use HookData::*;
    let task = HookTask {
        task_id: "job".into(),
        subject: "compare".into(),
        assignee: Some("writer".into()),
    };
    let change = HookSwitch {
        from_provider: Some("local".into()),
        from_model: Some("small".into()),
        to_provider: Some("backup".into()),
        to_model: "large".into(),
    };
    vec![
        PreCompact {
            trigger: CompactionTrigger::Pressure,
        },
        PostCompact {
            trigger: CompactionTrigger::Manual,
            summary: Some("shorter".into()),
        },
        SubagentStart {
            task: Some("proofread".into()),
        },
        SubagentStop {
            last_assistant_message: "finished".into(),
            stop_hook_active: true,
        },
        TaskCreated {
            task: task.clone(),
            description: Some("two versions".into()),
        },
        TaskCompleted { task },
        InstructionsLoaded {
            source: "notes".into(),
            load_reason: HookLoadReason::SkillActivated,
            id: Some("proofread".into()),
        },
        PreModelSwitch(change.clone()),
        PostModelSwitch(change),
        Notification {
            notification_type: HookNotification::ApprovalPending,
            message: "authorize this call".into(),
        },
    ]
}

fn expected() -> Test<Value> {
    Ok(serde_json::from_str(include_str!("hook_events.json"))?)
}

fn without_cwd(mut body: Value) -> Test<Value> {
    assert_eq!(
        body.as_object_mut().ok_or("object")?.remove("cwd"),
        Some(json!(std::env::current_dir()?))
    );
    Ok(body)
}

#[tokio::test]
async fn injected_fetch_sees_every_event_and_the_same_wire_identity() -> Test {
    let records = Arc::new(Mutex::new(Vec::new()));
    let log = records.clone();
    let hook = HttpHook::new(URL)?.header("X-Mode", "record").fetch(move |request| {
        let log = log.clone();
        async move {
            assert_eq!(request.url().as_str(), URL);
            assert_eq!(request.method(), "POST");
            assert_eq!(
                request.headers().get("x-mode").and_then(|v| v.to_str().ok()),
                Some("record")
            );
            assert_eq!(
                request.headers().get("content-type").and_then(|v| v.to_str().ok()),
                Some("application/json")
            );
            let bytes = request.body().and_then(|v| v.as_bytes()).unwrap_or_default();
            log.lock()
                .map_err(|_| ai_agent_sdk::Error::host("record request"))?
                .push(bytes.to_vec());
            Ok(http::Response::new(r#"{"systemMessage":"delivered"}"#).into())
        }
    });
    for data in events()? {
        let answer = hook.run(input(data)).await?;
        assert_eq!(answer.message(), Some("delivered"));
    }
    let actual = records
        .lock()
        .map_err(|_| "log")?
        .iter()
        .map(|bytes| without_cwd(serde_json::from_slice(bytes)?))
        .collect::<Test<Vec<_>>>()?;
    assert_eq!(Some(&json!(actual)), expected()?.get("wire"));
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn command_receives_nested_permission_denial_with_full_identity() -> Test {
    let path = std::env::temp_dir().join(format!("command-wire-{}.json", std::process::id()));
    let hook = ai_agent_sdk::CommandHook::new("/bin/sh").args([
        "-c",
        r#"IFS= read -r row; printf '%s' "$row" > "$1"; echo '{}'"#,
        "capture",
        path.to_str().ok_or("temp directory")?,
    ]);
    hook.run(input(denied())).await?;
    let bytes = std::fs::read(&path)?;
    std::fs::remove_file(path)?;
    let actual = without_cwd(serde_json::from_slice(&bytes)?)?;
    assert_eq!(Some(&actual), expected()?.get("command"));
    Ok(())
}

#[test]
fn settings_keep_all_events_including_task_and_model_changes() -> Test {
    let file = format!("all-hooks-{}.json", std::process::id());
    let root = std::env::current_dir()?;
    let path = root.join(&file);
    let mut hooks = serde_json::Map::new();
    for event in events()? {
        let name = input(event).event.name();
        hooks.insert(name.into(), json!([{"hooks":[{"type":"http","url":URL}]}]));
    }
    std::fs::write(&path, serde_json::to_vec(&json!({"hooks":hooks}))?)?;
    let settings = load_hooks_settings(&root, [file]);
    std::fs::remove_file(path)?;
    let settings = settings?;
    assert!(settings.diagnostics().is_empty());
    let mut names: Vec<_> = settings.entries().iter().map(|entry| entry.event().name()).collect();
    names.sort_unstable();
    assert_eq!(Some(&json!(names)), expected()?.get("settings"));
    Ok(())
}

fn project(answer: ai_agent_sdk::HookOutput) -> Value {
    let mut row = serde_json::Map::new();
    if let Some(choice) = answer.decision() {
        row.insert("decision".into(), json!(choice));
    }
    if let Some(reason) = answer.reason() {
        row.insert("reason".into(), json!(reason));
    }
    if let Some(args) = answer.replacement_arguments() {
        row.insert("updatedArgs".into(), args.clone());
    }
    if let Some(content) = answer.replacement_result() {
        row.insert("updatedResult".into(), json!(content));
    }
    if let Some(custom) = answer.instructions() {
        row.insert("customInstructions".into(), json!(custom));
    }
    Value::Object(row)
}

#[tokio::test]
async fn transports_retain_permission_changes_result_blocks_and_instructions() -> Test {
    use HookData::*;
    let mut replies = Vec::new();
    for data in events()? {
        let extra = match &data {
            PreToolUse { .. } => {
                json!({"permissionDecision":"ask","permissionDecisionReason":"review",
                "updatedInput":{"path":"notes"}})
            }
            PermissionRequest { .. } => {
                json!({"decision":{"behavior":"allow","updatedInput":{"path":"safe"}}})
            }
            PostToolUse { .. } => json!({"updatedToolOutput":"corrected"}),
            PreCompact { .. } => json!({"customInstructions":"keep the reasons"}),
            PreModelSwitch(_) => {
                json!({"permissionDecision":"ask","permissionDecisionReason":"keep selection"})
            }
            _ => continue,
        };
        let mut fields = extra.as_object().ok_or("fields")?.clone();
        fields.insert("hookEventName".into(), json!(data.event().name()));
        let response = json!({"hookSpecificOutput":fields}).to_string();
        let hook =
            HttpHook::new(URL)?.fetch(move |_| std::future::ready(Ok(http::Response::new(response.clone()).into())));
        replies.push(project(hook.run(input(data)).await?));
    }
    assert_eq!(Some(&json!(replies)), expected()?.get("replies"));
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn settings_route_load_and_runtime_diagnostics_to_the_same_listener() -> Test {
    let name = format!("handler-diagnostics-{}.json", std::process::id());
    let root = std::env::current_dir()?;
    let file = root.join(&name);
    let script = r#"IFS= read -r body; echo '{"unknown":1}'"#;
    let command = json!({"type":"command","command":"/bin/sh","args":["-c",script]});
    let hooks = json!({"PermissionDenied":[{"hooks":[{"type":"unknown"},command]}]});
    std::fs::write(&file, serde_json::to_vec(&json!({"hooks":hooks}))?)?;
    let notes = Arc::new(Mutex::new(Vec::new()));
    let log = notes.clone();
    let expected_file = file.clone();
    let settings = ai_agent_sdk::LoadHooksSettingsOptions::new([name])
        .project_dir(&root)
        .on_diagnostic(move |item| {
            if let Ok(mut rows) = log.lock() {
                rows.push(json!([
                    item.event,
                    item.file.as_deref() == expected_file.to_str(),
                    item.key,
                    item.message
                ]));
            }
        })
        .load();
    std::fs::remove_file(file)?;
    let settings = settings?;
    assert_eq!(settings.diagnostics().len(), 1);
    settings.entries().first().ok_or("entry")?.run(input(denied())).await?;
    assert_eq!(
        Some(&json!(*notes.lock().map_err(|_| "log")?)),
        expected()?.get("diagnostics")
    );
    Ok(())
}

#[tokio::test]
async fn process_launch_failure_is_a_hook_handler_error() {
    let hook = ai_agent_sdk::CommandHook::new("./missing-test-hook-4bb861b");
    let reply = hook.run(input(denied())).await;
    assert!(matches!(reply, Err(ai_agent_sdk::Error::HookHandler { .. })));
}

#[test]
fn lifecycle_names_match_fields_and_defaults_follow_the_public_contract() -> Test {
    use ai_agent_sdk::{DEFAULT_HOOK_TIMEOUT_MS, DEFAULT_STOP_HOOK_CONTINUATION_LIMIT, HookEvent};
    let reference = expected()?;
    let events = HookEvent::all().iter().map(|event| event.name()).collect::<Vec<_>>();
    let fields = HookEvent::all()
        .iter()
        .filter_map(|event| event.match_field().map(|field| (event.name(), field)))
        .collect::<std::collections::BTreeMap<_, _>>();
    assert_eq!(reference.get("events"), Some(&json!(events)));
    assert_eq!(reference.get("match"), Some(&json!(fields)));
    assert_eq!(reference.get("timeout"), Some(&json!(DEFAULT_HOOK_TIMEOUT_MS)));
    assert_eq!(
        reference.get("continuations"),
        Some(&json!(DEFAULT_STOP_HOOK_CONTINUATION_LIMIT))
    );
    Ok(())
}

#[test]
fn successful_and_failed_bodies_keep_fractional_milliseconds() -> Test {
    let mut rows = events()?;
    let mut checked = 0;
    for row in &mut rows {
        match row {
            HookData::PostToolUse { duration_ms, .. } | HookData::PostToolUseFailure { duration_ms, .. } => {
                *duration_ms = Some(std::time::Duration::from_micros(12_375));
                assert_eq!(json!(row).get("durationMs"), Some(&json!(12.375)));
                checked += 1;
            }
            _ => {}
        }
    }
    assert_eq!(checked, 2);
    Ok(())
}
