//! Check the exhaustive conversion against the wire's public discriminants.
use super::*;
use crate::{
    model::{ContentBlock, Message},
    run_engine::{
        ReasoningKind, TextPhase, ToolCall, ToolOutcome,
        deep::clarification::{PublicResponse, Request},
        protocol::publications::{AssistantContent, ContentTiming},
    },
};
use serde_json::json;

fn assistant() -> Box<AssistantContent> {
    Box::new(AssistantContent {
        message_id: "m".into(),
        text: String::from("visible").into(),
        timing: ContentTiming::Standalone,
        tool_call_ids: vec![],
        after_tool_call_ids: vec![],
    })
}

fn controls() -> Result<Vec<Event>, String> {
    let request = Request::from_args(
        "id".into(),
        (1, 1),
        &json!({ "questions": [
            {"id":"store","header":"Store","question":"Which?","options":[
                {"label":"A","description":"First"},{"label":"B","description":"Second"}]}
        ]}),
    )?;
    let approval = serde_json::from_value(json!({
        "approvalRequestId":"approval", "providerCallId":"p", "callId":"id", "toolName":"t", "turn":1, "step":1
    }))
    .map_err(|e| e.to_string())?;
    Ok(vec![
        Event::HookSystemMessage {
            agent_id: None,
            agent_type: None,
            run_id: "run".into(),
            conversation_id: "c".into(),
            hook_event_name: "SessionStart",
            message: "notice".into(),
            turn: None,
            step: None,
        },
        Event::UserInputRequest {
            request: Box::new(request.clone()),
        },
        Event::UserInputResponse {
            request: Box::new(request),
            response: PublicResponse::Answered(json!({})),
        },
        Event::ApprovalRequest { request: approval },
    ])
}

fn model_events() -> Vec<Event> {
    let phase = TextPhase::Unknown;
    let mut events = vec![
        Event::TurnStart { turn: 1 },
        Event::StepStart {
            turn: 1,
            step: 1,
            forced_final: None,
        },
        Event::StepEnd { turn: 1, step: 1 },
        Event::Usage { usage: Box::default() },
        Event::UsageProgress {
            usage: Box::default(),
            attempt_id: None,
        },
        Event::TextDelta {
            index: 0,
            text: "a".into(),
            phase,
        },
        Event::TextEnd {
            index: 0,
            text: String::from("a").into(),
            phase,
            incomplete: None,
        },
        Event::ReasoningDelta {
            index: 1,
            text: "b".into(),
            kind: ReasoningKind::Summary,
        },
        Event::ImageDelta {
            item_id: "i".into(),
            media_type: "image/png".into(),
            data: String::new(),
            partial_index: None,
        },
    ];
    events.extend(assistant_events(phase));
    events
}

fn assistant_events(phase: TextPhase) -> Vec<Event> {
    let message = Message {
        role: "assistant".into(),
        content: vec![],
        extra: Default::default(),
    };
    vec![
        Event::AssistantReplacement {
            from_message_id: "old".into(),
            message: message.clone(),
        },
        Event::AssistantMessage {
            message: message.into(),
            by_model: true,
        },
        Event::AssistantText {
            body: assistant(),
            phase,
        },
        Event::AssistantReasoning {
            body: assistant(),
            reasoning_kind: ReasoningKind::Content,
        },
        Event::AssistantNativeTool {
            message_id: "m".into(),
            call: ContentBlock {
                kind: "native-tool-call".into(),
                fields: Default::default(),
            },
        },
    ]
}

#[test]
fn all_event_names_agree() -> Result<(), String> {
    let call = ToolCall {
        call_id: "a".into(),
        tool_name: "read".into(),
        raw_arguments: "{}".into(),
    };
    let result = ToolOutcome::default().project(false).map_err(|e| e.to_string())?;
    let tools = [
        Event::ToolCall {
            call: call.clone(),
            recovered: false,
        },
        Event::ToolResult {
            call,
            result: result.into(),
            undefined_fields: None,
            dispatched: None,
            declined: None,
            recovered: None,
        },
    ];
    for event in controls()?.into_iter().chain(model_events()).chain(tools) {
        let wire = serde_json::to_value(&event).map_err(|e| e.to_string())?;
        assert_eq!(
            wire.get("type").and_then(|t| t.as_str()),
            Some(core_event(&event).kind())
        );
    }
    Ok(())
}
