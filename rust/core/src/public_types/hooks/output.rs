use super::*;

record! {
    internal inline data HookEventOutputMapPreToolUsePart2 {
        readonly decision: HookEventOutputMapPreToolUsePart2Decision => "decision", "Option::is_none";
        readonly reason: String => "reason", "Option::is_none";
        #[doc = "Replaces the whole argument object. It is re-validated with the tool's"]
        #[doc = "`parse` and re-checked by later policy; it is never a validation bypass."]
        readonly updated_args: Unknown => "updatedArgs", "Option::is_none";
    }
}

literals! {
    internal inline HookEventOutputMapPermissionRequestDecision {
        Allow => "allow",
        Deny => "deny",
        Abort => "abort",
    }
}

record! {
    internal inline data HookEventOutputMapPermissionRequest {
        readonly decision: HookEventOutputMapPermissionRequestDecision => "decision", "Option::is_none";
        readonly reason: String => "reason", "Option::is_none";
        readonly updated_args: Unknown => "updatedArgs", "Option::is_none";
    }
}

record! {
    internal inline data HookEventOutputMapPostToolUsePart3 {
        #[doc = "Replaces what the model sees. The tool has already run."]
        readonly updated_result: ReadonlyArray<ContentBlock> => "updatedResult", "Option::is_none";
    }
}

record! {
    internal inline data HookEventOutputMapPreCompactPart2 {
        readonly custom_instructions: String => "customInstructions", "Option::is_none";
    }
}

literals! {
    internal inline HookEventOutputMapPreModelSwitchDecision {
        Allow => "allow",
        Deny => "deny",
    }
}

record! {
    internal inline data HookEventOutputMapPreModelSwitch {
        readonly decision: HookEventOutputMapPreModelSwitchDecision => "decision", "Option::is_none";
        readonly reason: String => "reason", "Option::is_none";
    }
}

record! {
    #[doc = "Per-event outputs. Fields an event does not list are ignored for it."]
    exported named data HookEventOutputMap {
        mutable session_start: ContextOutput => "SessionStart";
        mutable session_end: Obj => "SessionEnd";
        mutable user_prompt_submit:
            And<And<BlockOutput, ContextOutput>, HookEventOutputMapUserPromptSubmitPart3>
            => "UserPromptSubmit";
        mutable pre_tool_use: And<ContextOutput, HookEventOutputMapPreToolUsePart2> => "PreToolUse";
        mutable permission_request: HookEventOutputMapPermissionRequest => "PermissionRequest";
        mutable permission_denied: ContextOutput => "PermissionDenied";
        mutable post_tool_use:
            And<And<BlockOutput, ContextOutput>, HookEventOutputMapPostToolUsePart3>
            => "PostToolUse";
        mutable post_tool_use_failure: ContextOutput => "PostToolUseFailure";
        mutable post_tool_batch: And<BlockOutput, ContextOutput> => "PostToolBatch";
        #[doc = "`block` keeps the agent working; `reason` is given to the model."]
        mutable stop: BlockOutput => "Stop";
        mutable stop_failure: Obj => "StopFailure";
        mutable pre_compact: And<BlockOutput, HookEventOutputMapPreCompactPart2> => "PreCompact";
        mutable post_compact: ContextOutput => "PostCompact";
        mutable subagent_start: And<BlockOutput, ContextOutput> => "SubagentStart";
        mutable subagent_stop: BlockOutput => "SubagentStop";
        mutable task_created: BlockOutput => "TaskCreated";
        mutable task_completed: BlockOutput => "TaskCompleted";
        mutable instructions_loaded: Obj => "InstructionsLoaded";
        mutable pre_model_switch: HookEventOutputMapPreModelSwitch => "PreModelSwitch";
        mutable post_model_switch: ContextOutput => "PostModelSwitch";
        mutable notification: Obj => "Notification";
    }
}

alias! {
    exported HookOutput<E: HookEvent = HookEventName> = And<HookCommonOutput, Index<HookEventOutputMap, E>>;
}

alias! {
    exported HookHandler<E: HookEvent = HookEventName> = JsFn<
        (Arg<symbols::Input, HookInput<E>>,),
        Either<HookOutput<E>, Either<Void, Promise<Either<HookOutput<E>, Void>>>>
    >;
}

literals! {
    #[doc = "What a handler failure (throw, timeout, invalid output) does."]
    #[doc = "- `ignore` (default): log, report a `hook` operation error for synchronous registrations,"]
    #[doc = "  and proceed as if the handler returned nothing."]
    #[doc = "- `block`: treat the failure as the event's blocking decision (`deny` for tool"]
    #[doc = "  and permission events, `block` elsewhere). No effect on events that cannot block."]
    exported named HookFailurePolicy {
        Ignore => "ignore",
        Block => "block",
    }
}

union! {
    internal inline host HookRegistrationMatcher {
        Text(String),
        RegExp(RegExp),
    }
}

record! {
    exported named host HookRegistration<E: HookEvent = HookEventName> {
        #[doc = "Label used in errors, logs and accounting. Defaults to `<event>#<index>`."]
        readonly id: String => "id", "Option::is_none";
        #[doc = "Filters on the event's subject (see {@link HOOK_MATCH_FIELD}). A string is an"]
        #[doc = "exact name or a `|`-separated list of exact names; `'*'` or omitted matches all."]
        #[doc = "Use a RegExp for patterns. Ignored on events without a match field."]
        readonly matcher: HookRegistrationMatcher => "matcher", "Option::is_none";
        readonly handler: HookHandler<E> => "handler";
        #[doc = "Per-handler deadline. Defaults to {@link DEFAULT_HOOK_TIMEOUT_MS}."]
        readonly timeout_ms: f64 => "timeoutMs", "Option::is_none";
        readonly on_failure: HookFailurePolicy => "onFailure", "Option::is_none";
        #[doc = "Fire and forget: the event does not wait, and the output is ignored except"]
        #[doc = "`systemMessage` and `additionalContext`, which are delivered on the next step."]
        readonly r#async: bool => "async", "Option::is_none";
    }
}

exception! {
    exported HooksConfig = JsRef<symbols::HooksConfig>;
    mapped => r#"{
  readonly [E in HookEventName]?: readonly HookRegistration<E>[]
}"#
}
