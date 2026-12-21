use super::*;

exception! {
    exported HookEventName = String;
    value_index => r#"typeof HOOK_EVENT_NAMES[number]"#
}

record! {
    #[doc = "A plain error description; hooks never receive live Error objects."]
    exported named data HookErrorInfo {
        readonly message: String => "message";
        readonly code: String => "code", "Option::is_none";
    }
}

record! {
    #[doc = "Fields present on every hook input."]
    exported named host HookBaseInput<E: HookEvent = HookEventName> {
        readonly hook_event_name: E => "hookEventName";
        #[doc = "The session's conversation id, when the event belongs to a session."]
        readonly conversation_id: String => "conversationId", "Option::is_none";
        #[doc = "The run (one `run`/`stream` call) the event belongs to, when any."]
        readonly run_id: String => "runId", "Option::is_none";
        readonly turn: f64 => "turn", "Option::is_none";
        readonly step: f64 => "step", "Option::is_none";
        #[doc = "Set when the event fires inside a managed-team worker or delegated agent."]
        readonly agent_id: String => "agentId", "Option::is_none";
        readonly agent_type: String => "agentType", "Option::is_none";
        #[doc = "Aborted when the run is cancelled or the hook's own timeout passes."]
        readonly signal: AbortSignal => "signal";
    }
}

record! {
    internal named data ToolIdentity {
        readonly tool_name: String => "toolName";
        readonly tool_call_id: ToolCallId => "toolCallId";
        #[doc = "Set when a program tool made this call: the outer call's id."]
        readonly parent_call_id: ToolCallId => "parentCallId", "Option::is_none";
        #[doc = "Parsed, validated arguments."]
        readonly args: Unknown => "args";
    }
}

literals! {
    internal inline HookEventInputMapSessionStartSource {
        Startup => "startup",
        Resume => "resume",
    }
}

record! {
    internal inline data HookEventInputMapSessionStart {
        readonly source: HookEventInputMapSessionStartSource => "source";
    }
}

literals! {
    internal inline HookEventInputMapSessionEndReason {
        Close => "close",
        Reset => "reset",
        Error => "error",
        Other => "other",
    }
}

record! {
    internal inline data HookEventInputMapSessionEnd {
        readonly reason: HookEventInputMapSessionEndReason => "reason";
    }
}

record! {
    internal inline data HookEventInputMapUserPromptSubmit {
        #[doc = "Concatenated text of the submitted input."]
        readonly prompt: String => "prompt";
        readonly message: UserMessage => "message";
    }
}

record! {
    internal inline data HookEventInputMapPreToolUsePart2 {
        readonly raw_arguments: String => "rawArguments";
    }
}

record! {
    internal inline data HookEventInputMapPermissionRequestPart2 {
        readonly reason: String => "reason", "Option::is_none";
    }
}

literals! {
    internal inline HookEventInputMapPermissionDeniedPart2By {
        Hook => "hook",
        Interceptor => "interceptor",
        Approver => "approver",
    }
}

record! {
    internal inline data HookEventInputMapPermissionDeniedPart2 {
        readonly reason: String => "reason";
        readonly by: HookEventInputMapPermissionDeniedPart2By => "by";
    }
}

record! {
    internal inline data HookEventInputMapPostToolUsePart2 {
        readonly result: ToolExecutionResult => "result";
        readonly duration_ms: f64 => "durationMs", "Option::is_none";
    }
}

record! {
    internal inline data HookEventInputMapPostToolUseFailurePart2 {
        readonly error: HookErrorInfo => "error";
        readonly result: ToolExecutionResult => "result";
        readonly duration_ms: f64 => "durationMs", "Option::is_none";
    }
}

record! {
    internal inline data HookEventInputMapPostToolBatchCallsItem {
        readonly tool_name: String => "toolName";
        readonly tool_call_id: ToolCallId => "toolCallId";
        readonly is_error: bool => "isError";
    }
}

record! {
    internal inline data HookEventInputMapPostToolBatch {
        readonly calls: ReadonlyArray<HookEventInputMapPostToolBatchCallsItem> => "calls";
    }
}

record! {
    internal inline data HookEventInputMapStop {
        readonly last_assistant_message: String => "lastAssistantMessage";
        readonly reason: TurnEndReason => "reason";
        #[doc = "True when an earlier Stop hook in this run already forced a continuation."]
        readonly stop_hook_active: bool => "stopHookActive";
    }
}

record! {
    internal inline data HookEventInputMapStopFailure {
        readonly error: HookErrorInfo => "error";
        readonly reason: TurnEndReason => "reason";
    }
}

record! {
    internal inline data HookEventInputMapPreCompact {
        readonly trigger: CompactionTrigger => "trigger";
    }
}

record! {
    internal inline data HookEventInputMapPostCompact {
        readonly trigger: CompactionTrigger => "trigger";
        readonly summary: String => "summary", "Option::is_none";
    }
}

record! {
    internal inline data HookEventInputMapSubagentStart {
        readonly agent_id: String => "agentId";
        readonly agent_type: String => "agentType", "Option::is_none";
        readonly task: String => "task", "Option::is_none";
    }
}

record! {
    internal inline data HookEventInputMapSubagentStop {
        readonly agent_id: String => "agentId";
        readonly agent_type: String => "agentType", "Option::is_none";
        readonly last_assistant_message: String => "lastAssistantMessage";
        readonly stop_hook_active: bool => "stopHookActive";
    }
}

record! {
    internal inline data HookEventInputMapTaskCreated {
        readonly task_id: String => "taskId";
        readonly subject: String => "subject";
        readonly description: String => "description", "Option::is_none";
        readonly assignee: String => "assignee", "Option::is_none";
    }
}

record! {
    internal inline data HookEventInputMapTaskCompleted {
        readonly task_id: String => "taskId";
        readonly subject: String => "subject";
        readonly assignee: String => "assignee", "Option::is_none";
    }
}

literals! {
    internal inline HookEventInputMapInstructionsLoadedLoadReason {
        SessionStart => "session-start",
        SkillActivated => "skill-activated",
        Lazy => "lazy",
    }
}

record! {
    internal inline data HookEventInputMapInstructionsLoaded {
        readonly source: String => "source";
        readonly load_reason: HookEventInputMapInstructionsLoadedLoadReason => "loadReason";
        readonly id: String => "id", "Option::is_none";
    }
}

literals! {
    internal inline HookEventInputMapNotificationNotificationType {
        ApprovalPending => "approval-pending",
        UserInputRequested => "user-input-requested",
        BudgetWarning => "budget-warning",
        Other => "other",
    }
}

record! {
    internal inline data HookEventInputMapNotification {
        readonly notification_type: HookEventInputMapNotificationNotificationType => "notificationType";
        readonly message: String => "message";
    }
}

record! {
    #[doc = "Per-event input payloads (without the base fields)."]
    exported named data HookEventInputMap {
        mutable session_start: HookEventInputMapSessionStart => "SessionStart";
        mutable session_end: HookEventInputMapSessionEnd => "SessionEnd";
        mutable user_prompt_submit: HookEventInputMapUserPromptSubmit => "UserPromptSubmit";
        mutable pre_tool_use: And<ToolIdentity, HookEventInputMapPreToolUsePart2> => "PreToolUse";
        mutable permission_request: And<ToolIdentity, HookEventInputMapPermissionRequestPart2> => "PermissionRequest";
        mutable permission_denied: And<ToolIdentity, HookEventInputMapPermissionDeniedPart2> => "PermissionDenied";
        mutable post_tool_use: And<ToolIdentity, HookEventInputMapPostToolUsePart2> => "PostToolUse";
        mutable post_tool_use_failure:
            And<ToolIdentity, HookEventInputMapPostToolUseFailurePart2>
            => "PostToolUseFailure";
        mutable post_tool_batch: HookEventInputMapPostToolBatch => "PostToolBatch";
        mutable stop: HookEventInputMapStop => "Stop";
        mutable stop_failure: HookEventInputMapStopFailure => "StopFailure";
        mutable pre_compact: HookEventInputMapPreCompact => "PreCompact";
        mutable post_compact: HookEventInputMapPostCompact => "PostCompact";
        mutable subagent_start: HookEventInputMapSubagentStart => "SubagentStart";
        mutable subagent_stop: HookEventInputMapSubagentStop => "SubagentStop";
        mutable task_created: HookEventInputMapTaskCreated => "TaskCreated";
        mutable task_completed: HookEventInputMapTaskCompleted => "TaskCompleted";
        mutable instructions_loaded: HookEventInputMapInstructionsLoaded => "InstructionsLoaded";
        mutable pre_model_switch: ModelSwitchInput => "PreModelSwitch";
        mutable post_model_switch: ModelSwitchInput => "PostModelSwitch";
        mutable notification: HookEventInputMapNotification => "Notification";
    }
}

record! {
    internal named data ModelSwitchInput {
        readonly from_model: String => "fromModel", "Option::is_none";
        readonly to_model: String => "toModel";
        readonly from_provider: String => "fromProvider", "Option::is_none";
        readonly to_provider: String => "toProvider", "Option::is_none";
    }
}

alias! {
    exported HookInput<E: HookEvent = HookEventName> = And<HookBaseInput<E>, Index<HookEventInputMap, E>>;
}

record! {
    #[doc = "Output fields any handler may return."]
    exported named data HookCommonOutput {
        #[doc = "`false` ends the run after the current event, with {@link stopReason}."]
        readonly r#continue: bool => "continue", "Option::is_none";
        readonly stop_reason: String => "stopReason", "Option::is_none";
        #[doc = "Shown to the application (as a run event), never to the model."]
        readonly system_message: String => "systemMessage", "Option::is_none";
    }
}

record! {
    internal named data ContextOutput {
        #[doc = "Text added to the model's context, as an app-sourced message."]
        readonly additional_context: String => "additionalContext", "Option::is_none";
    }
}

literals! {
    internal inline BlockOutputDecision {
        Block => "block",
    }
}

record! {
    internal named data BlockOutput {
        readonly decision: BlockOutputDecision => "decision", "Option::is_none";
        readonly reason: String => "reason", "Option::is_none";
    }
}

record! {
    internal inline data HookEventOutputMapUserPromptSubmitPart3 {
        #[doc = "Replaces the submitted text before the model sees it."]
        readonly updated_prompt: String => "updatedPrompt", "Option::is_none";
    }
}

literals! {
    internal inline HookEventOutputMapPreToolUsePart2Decision {
        Allow => "allow",
        Deny => "deny",
        Ask => "ask",
    }
}
