use ai_agent_sdk_core::public_types::{
    HookCommonOutput, ManagedAgentSpawnContext, ManagedAgentSpawnRequest, ManagedAgentWorkerResult,
};
use serde_json::{Value, json};

#[test]
fn public_options_round_trip_json_keys_and_literals() -> serde_json::Result<()> {
    let json = json!({
        "task": "Review the tests",
        "context": "fork",
        "dependsOn": [],
        "writes": ["tests/"],
    });
    let request: ManagedAgentSpawnRequest = serde_json::from_value(json.clone())?;
    assert_eq!(request.context, Some(ManagedAgentSpawnContext::Fork));
    assert_eq!(request.depends_on, Some(Vec::new()));
    assert_eq!(request.name, None);
    assert_eq!(serde_json::to_value(request)?, json);
    Ok(())
}

#[test]
fn public_results_distinguish_missing_and_explicit_json_null() -> serde_json::Result<()> {
    let missing = json!({
        "worker": "reviewer",
        "agentId": "agent-1",
        "conversationId": "conversation-1",
        "text": "",
        "succeeded": true,
    });
    let result: ManagedAgentWorkerResult = serde_json::from_value(missing.clone())?;
    assert_eq!(result.structured, None);
    assert_eq!(serde_json::to_value(result)?, missing);

    let mut explicit_null = missing;
    if let Value::Object(fields) = &mut explicit_null {
        fields.insert("structured".into(), Value::Null);
    }
    let result: ManagedAgentWorkerResult = serde_json::from_value(explicit_null.clone())?;
    assert_eq!(result.structured, Some(Value::Null));
    assert_eq!(serde_json::to_value(result)?, explicit_null);
    Ok(())
}

#[test]
fn optional_scalar_rejects_null_and_preserves_false() -> serde_json::Result<()> {
    let json = json!({"continue": false, "stopReason": "complete"});
    let output: HookCommonOutput = serde_json::from_value(json.clone())?;
    assert_eq!(output.r#continue, Some(false));
    assert_eq!(serde_json::to_value(output)?, json);
    assert!(serde_json::from_value::<HookCommonOutput>(json!({"continue": null})).is_err());
    Ok(())
}

#[test]
fn content_discriminants_select_typed_nested_variants() -> serde_json::Result<()> {
    use ai_agent_sdk_core::public_types::{ContentBlock, ImageMediaType, ImageSource};

    let json = json!({
        "type": "image",
        "source": { "kind": "base64", "mediaType": "image/png", "data": "YQ==" },
    });
    let block: ContentBlock = serde_json::from_value(json.clone())?;
    let ContentBlock::Image(image) = &block else {
        return Err(serde::de::Error::custom("expected a typed image block"));
    };
    assert!(matches!(
        &image.source,
        ImageSource::Base64(source) if source.media_type == ImageMediaType::Png
    ));
    assert_eq!(serde_json::to_value(block)?, json);
    assert!(serde_json::from_value::<ContentBlock>(json!({"type": "text", "data": "YQ=="})).is_err());
    Ok(())
}

#[test]
fn resolved_spawn_flattens_base_and_requires_resolved_fields() -> serde_json::Result<()> {
    use ai_agent_sdk_core::public_types::ResolvedManagedAgentSpawnRequest;

    let json = json!({
        "task": "Review a patch",
        "role": "reviewer",
        "name": "worker_1",
        "context": "fresh",
        "dependsOn": [],
        "writes": [],
    });
    let resolved: ResolvedManagedAgentSpawnRequest = serde_json::from_value(json.clone())?;
    assert_eq!(resolved.base.value.task, "Review a patch");
    assert_eq!(resolved.base.value.name, None);
    assert_eq!(resolved.name, "worker_1");
    assert_eq!(serde_json::to_value(resolved)?, json);
    assert!(serde_json::from_value::<ResolvedManagedAgentSpawnRequest>(json!({"task": "Review"})).is_err());
    Ok(())
}

#[test]
fn team_events_choose_known_variants_before_external_payloads() -> serde_json::Result<()> {
    use ai_agent_sdk_core::public_types::AgentTeamEvent;

    let known = json!({"type": "team-disposed", "teamId": "team-1"});
    let event: AgentTeamEvent = serde_json::from_value(known.clone())?;
    assert!(matches!(&event, AgentTeamEvent::TeamDisposed(record) if record.team_id == "team-1"));
    assert_eq!(serde_json::to_value(event)?, known);

    let external = json!({"type": "progress-update", "details": ["working"]});
    let event: AgentTeamEvent = serde_json::from_value(external.clone())?;
    assert!(matches!(&event, AgentTeamEvent::External(_)));
    assert_eq!(serde_json::to_value(event)?, external);
    Ok(())
}

#[test]
fn runtime_event_combines_numeric_schema_version_with_typed_payload() -> serde_json::Result<()> {
    use ai_agent_sdk_core::public_types::{RuntimeAgentEventPayload, RuntimeAgentRunEvent};

    let json = json!({
        "schemaVersion": 1,
        "runId": "run",
        "traceId": "trace",
        "sequence": 2,
        "type": "tool-call",
        "callId": "call",
        "name": "inspect",
        "input": {"path": "docs"},
    });
    let event: RuntimeAgentRunEvent = serde_json::from_value(json.clone())?;
    assert!(matches!(&event.right, RuntimeAgentEventPayload::ToolCall(payload) if payload.call_id == "call"));
    let mut encoded = serde_json::to_value(event)?;
    let Value::Object(fields) = &mut encoded else {
        return Err(serde::de::Error::custom("expected an event object"));
    };
    // TypeScript number treats both JSON spellings of the sequence as the same value.
    let sequence = fields.insert("sequence".into(), json!(2));
    assert_eq!(sequence.as_ref().and_then(Value::as_f64), Some(2.0));
    assert_eq!(encoded, json);

    let mut wrong_version = json;
    if let Some(fields) = wrong_version.as_object_mut() {
        fields.insert("schemaVersion".into(), json!(2));
    }
    assert!(serde_json::from_value::<RuntimeAgentRunEvent>(wrong_version).is_err());
    Ok(())
}

#[test]
fn observations_validate_schema_version_and_keep_payload_types() -> serde_json::Result<()> {
    use ai_agent_sdk_core::public_types::contracts::observation::event::{ObservationEvent, ObservationEventName};

    let fixture = json!({
        "schemaVersion": 1, "eventId": "event", "sequence": 1.0, "name": "sdk.log", "phase": "point",
        "occurredAt": "2026-12-07T00:00:00Z", "monotonicMs": 4.0, "priority": "normal",
        "resource": {"sdkName": "ai-agent-sdk", "sdkVersion": "0.1.19", "runtime": "node"},
        "correlation": {"traceId": "trace", "spanId": "span", "parentSpanId": null, "runId": "run"},
        "data": {"logged": true},
    });
    let event: ObservationEvent = serde_json::from_value(fixture.clone())?;
    assert_eq!(event.name, ObservationEventName::SdkLog);
    assert_eq!(event.data.get("logged"), Some(&Value::Bool(true)));
    assert_eq!(serde_json::to_value(event)?, fixture);
    let mut invalid = fixture;
    if let Some(fields) = invalid.as_object_mut() {
        fields.insert("schemaVersion".into(), json!(2));
    }
    assert!(serde_json::from_value::<ObservationEvent>(invalid).is_err());
    Ok(())
}

#[test]
fn assistant_message_narrows_inherited_role_and_source() -> serde_json::Result<()> {
    use ai_agent_sdk_core::public_types::contracts::message::value::AssistantMessage;

    let fixture = json!({
        "id": "message",
        "role": "assistant",
        "source": {"kind": "model", "provider": "route", "model": "model", "replayState": null},
        "content": [{"type": "text", "text": "reply"}],
    });
    let message: AssistantMessage = serde_json::from_value(fixture.clone())?;
    assert_eq!(message.base.id.value, "message");
    assert_eq!(message.source.base.replay_state, Some(Value::Null));
    assert_eq!(serde_json::to_value(message)?, fixture);
    let mut invalid = fixture;
    if let Some(fields) = invalid.as_object_mut() {
        fields.insert("role".into(), json!("user"));
    }
    assert!(serde_json::from_value::<AssistantMessage>(invalid).is_err());
    Ok(())
}

#[test]
fn undefined_tool_value_is_omitted_and_explicit_null_is_retained() -> serde_json::Result<()> {
    use ai_agent_sdk_core::public_types::contracts::agent::tool::definition::{ToolExecutionResult, ToolSuccess};

    let missing = json!({"isError": false, "content": []});
    let success: ToolSuccess = serde_json::from_value(missing.clone())?;
    assert_eq!(success.value, None);
    assert_eq!(serde_json::to_value(success)?, missing);

    let null = json!({"isError": false, "content": [], "value": null});
    let success: ToolExecutionResult = serde_json::from_value(null.clone())?;
    assert!(matches!(&success, ToolExecutionResult::ToolSuccess(result) if result.value == Some(Value::Null)));
    assert_eq!(serde_json::to_value(success)?, null);
    Ok(())
}
