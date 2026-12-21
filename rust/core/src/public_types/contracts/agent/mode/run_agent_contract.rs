//! Core contract schema for `agent/mode/run-agent-contract.ts`.

use crate::public_types::contracts::agent::r#loop::event_types::AgentEvent;
use crate::public_types::contracts::agent::r#loop::event_types::TurnHooks;
use crate::public_types::contracts::agent::r#loop::event_types::TurnOutcome;
use crate::public_types::contracts::agent::r#loop::turn::types::RunTurnOptions;
use crate::public_types::contracts::agent::r#loop::types::TurnBounds;
use crate::public_types::contracts::agent::mode::user_input::UserInputBroker;
use crate::public_types::contracts::agent::mode::user_input::UserInputRequest;
use crate::public_types::contracts::agent::mode::user_input::UserInputResponse;
use crate::public_types::contracts::message::value::Message;
use crate::public_types::*;
schema_ref!(data CallConfig [CallConfig] => "CallConfig");
schema_ref!(host ToolCatalog => "ToolCatalog");
schema_ref!(host LifecycleHooksConfig => "LifecycleHooksConfig");
schema_ref!(host LifecycleScope => "LifecycleScope");
schema_ref!(host HookMessageEvent => "HookMessageEvent");

literals! {
    #[doc = "Default high-level runtime requested by this SDK; `runTurn` remains provider-neutral."]
    exported named AgentMode {
        Basic => "basic",
        Deep => "deep",
        DeepHumanInLoop => "deep-human-in-loop",
    }
}

literals! {
    internal inline AgentRunCommonBase1Argument2Value {
        Bounds => "bounds",
        Commentary => "commentary",
        Config => "config",
        Hooks => "hooks",
        System => "system",
        Tools => "tools",
    }
}

literals! {
    internal inline AgentRunCommonMaxTurnsAutoValue {
        Auto => "auto",
    }
}

union! {
    internal inline data AgentRunCommonMaxTurnsUnion {
        Number(f64),
        Auto(AgentRunCommonMaxTurnsAutoValue),
    }
}

literals! {
    internal inline AgentRunCommonBoundsArgument2Value {
        MaxSteps => "maxSteps",
    }
}

literals! {
    internal inline AgentRunCommonCommentaryKeyValue {
        Commentary => "commentary",
    }
}

record! {
    internal named host AgentRunCommon extends [Omit<RunTurnOptions, AgentRunCommonBase1Argument2Value>]
        flatten [base: Omit<RunTurnOptions, AgentRunCommonBase1Argument2Value>] {
        #[doc = "Explicit low-level model binding; composition users can select a configured provider default instead."]
        readonly config: CallConfig => "config";
        readonly tools: ToolCatalog => "tools", "Option::is_none";
        readonly system: String => "system", "Option::is_none";
        #[doc = "Model steps per prompt; 'auto' keeps completion and resource guards only."]
        readonly max_turns: AgentRunCommonMaxTurnsUnion => "maxTurns", "Option::is_none";
        readonly bounds: Omit<Partial<TurnBounds>, AgentRunCommonBoundsArgument2Value> => "bounds", "Option::is_none";
        readonly commentary: Index<RunTurnOptions, AgentRunCommonCommentaryKeyValue> => "commentary", "Option::is_none";
        readonly hooks: TurnHooks => "hooks", "Option::is_none";
        readonly lifecycle_hooks: LifecycleHooksConfig => "lifecycleHooks", "Option::is_none";
        #[doc = "@internal Session-owned lifecycle scope."]
        readonly lifecycle_scope: LifecycleScope => "lifecycleScope", "Option::is_none";
    }
}

literals! {
    internal inline BasicAgentOptionsModeValue {
        Basic => "basic",
    }
}

record! {
    exported named host BasicAgentOptions extends [AgentRunCommon] flatten [base: AgentRunCommon] {
        readonly mode: BasicAgentOptionsModeValue => "mode", "Option::is_none";
    }
}

literals! {
    internal inline DeepAgentOptionsModeValue {
        Deep => "deep",
    }
}

record! {
    exported named host DeepAgentOptions extends [AgentRunCommon] flatten [base: AgentRunCommon] {
        readonly mode: DeepAgentOptionsModeValue => "mode";
        #[doc = "Optional in deep mode: expose a blocking clarification tool when configured."]
        readonly user_input: UserInputBroker => "userInput", "Option::is_none";
        #[doc = "How long a question waits for its answer; see {@link HumanInLoopAgentOptions.userInputTimeoutMs}."]
        readonly user_input_timeout_ms: f64 => "userInputTimeoutMs", "Option::is_none";
    }
}

literals! {
    internal inline HumanInLoopAgentOptionsModeValue {
        DeepHumanInLoop => "deep-human-in-loop",
    }
}

record! {
    exported named host HumanInLoopAgentOptions extends [AgentRunCommon] flatten [base: AgentRunCommon] {
        readonly mode: HumanInLoopAgentOptionsModeValue => "mode";
        #[doc = "Required in HIL mode: the tool call remains parked until this broker answers."]
        readonly user_input: UserInputBroker => "userInput";
        #[doc = "How long a question waits for its answer, independent of"]
        #[doc = "`bounds.maxToolDurationMs` (which defaults it). When it passes, the model"]
        #[doc = "is told the person did not answer and continues without the answer; it is"]
        #[doc = "not treated as the person dismissing the question."]
        readonly user_input_timeout_ms: f64 => "userInputTimeoutMs", "Option::is_none";
    }
}

union! {
    exported named host RunAgentOptions {
        BasicAgentOptions(Box<BasicAgentOptions>),
        DeepAgentOptions(Box<DeepAgentOptions>),
        HumanInLoopAgentOptions(Box<HumanInLoopAgentOptions>),
    }
}

record! {
    exported named data CompletionSubmission {
        readonly summary: String => "summary";
        readonly evidence: ReadonlyArray<String> => "evidence";
    }
}

record! {
    exported named data AgentRunOutcome extends [TurnOutcome] flatten [base: TurnOutcome] {
        readonly mode: AgentMode => "mode";
        #[doc = "Deep modes are complete only after the model explicitly submits its self-check."]
        readonly completed: bool => "completed";
        readonly completion: CompletionSubmission => "completion", "Option::is_none";
    }
}

literals! {
    internal inline AgentModeStartEventTypeValue {
        AgentStart => "agent-start",
    }
}

union! {
    internal inline data AgentModeStartEventMaxTurnsUnion {
        Number(f64),
        Auto(AgentRunCommonMaxTurnsAutoValue),
    }
}

record! {
    internal named data AgentModeStartEvent {
        readonly r#type: AgentModeStartEventTypeValue => "type";
        readonly mode: AgentMode => "mode";
        readonly max_turns: AgentModeStartEventMaxTurnsUnion => "maxTurns";
    }
}

literals! {
    internal inline UserInputRequestEventTypeValue {
        UserInputRequest => "user-input-request",
    }
}

record! {
    internal named data UserInputRequestEvent {
        readonly r#type: UserInputRequestEventTypeValue => "type";
        readonly request: UserInputRequest => "request";
    }
}

literals! {
    internal inline UserInputResponseEventTypeValue {
        UserInputResponse => "user-input-response",
    }
}

literals! {
    internal inline UserInputResponseEventResponseAbortValue {
        Abort => "abort",
    }
}

union! {
    internal inline data UserInputResponseEventResponseUnion {
        UserInputResponse(Box<UserInputResponse>),
        Abort(UserInputResponseEventResponseAbortValue),
    }
}

record! {
    internal named data UserInputResponseEvent {
        readonly r#type: UserInputResponseEventTypeValue => "type";
        readonly request: UserInputRequest => "request";
        readonly response: UserInputResponseEventResponseUnion => "response";
    }
}

literals! {
    internal inline AgentModeEndEventTypeValue {
        AgentEnd => "agent-end",
    }
}

record! {
    internal named data AgentModeEndEvent {
        readonly r#type: AgentModeEndEventTypeValue => "type";
        readonly outcome: AgentRunOutcome => "outcome";
    }
}

literals! {
    internal inline AssistantReplacementEventTypeValue {
        AssistantReplacement => "assistant-replacement",
    }
}

literals! {
    internal inline AssistantReplacementEventFromMessageIdKeyValue {
        Id => "id",
    }
}

record! {
    internal named data AssistantReplacementEvent {
        readonly r#type: AssistantReplacementEventTypeValue => "type";
        readonly from_message_id: Index<Message, AssistantReplacementEventFromMessageIdKeyValue> => "fromMessageId";
        readonly message: Message => "message";
    }
}

union! {
    exported named host AgentRunEvent {
        AgentEvent(Box<AgentEvent>),
        HookMessageEvent(Box<HookMessageEvent>),
        AssistantReplacementEvent(Box<AssistantReplacementEvent>),
        AgentModeStartEvent(Box<AgentModeStartEvent>),
        UserInputRequestEvent(Box<UserInputRequestEvent>),
        UserInputResponseEvent(Box<UserInputResponseEvent>),
        AgentModeEndEvent(Box<AgentModeEndEvent>),
    }
}

literals! {
    internal inline DeepStateCompletionInvalidatedToolValue {
        Tool => "tool",
    }
}

literals! {
    internal inline DeepStateCompletionInvalidatedInputValue {
        Input => "input",
    }
}

union! {
    internal inline data DeepStateCompletionInvalidatedUnion {
        Tool(DeepStateCompletionInvalidatedToolValue),
        Input(DeepStateCompletionInvalidatedInputValue),
        Undefined(Undefined),
    }
}

record! {
    exported named data DeepState {
        mutable completion: CompletionSubmission as Either<CompletionSubmission, Undefined> => "completion",
            "Option::is_none", required;
        mutable completion_seq: f64 => "completionSeq", "Option::is_none";
        mutable user_aborted: bool => "userAborted";
        mutable unverified_answers: f64 => "unverifiedAnswers";
        mutable completion_invalidated: DeepStateCompletionInvalidatedUnion => "completionInvalidated";
        #[doc = "Text held back by the self-check gate and its position in history."]
        mutable draft_answer: String as Either<String, Undefined> => "draftAnswer", "Option::is_none", required;
        mutable draft_seq: f64 as Either<f64, Undefined> => "draftSeq", "Option::is_none", required;
        mutable orphan_marker_nudged: bool => "orphanMarkerNudged";
        mutable marker_cut: bool => "markerCut";
        mutable marker_reply: bool => "markerReply";
        mutable resolved_marker_answer: String => "resolvedMarkerAnswer", "Option::is_none";
    }
}

publish_schema! {
    emit {
        link(type_only [[LifecycleScope], [HookMessageEvent], [LifecycleHooksConfig]] from
            "../../internal/rust-host/agent-hook-registry.ts");
        link(type_only [[Message]] from "../../message/index.ts");
        link(type_only [[CallConfig]] from "../../contract/index.ts");
        link(type_only [[RunTurnOptions]] from "../loop/run-turn.ts");
        section();
        link(type_only [[AgentEvent], [TurnBounds], [TurnHooks], [TurnOutcome]] from "../loop/types.ts");
        link(type_only [[ToolCatalog]] from "../tool/registry.ts");
        link(type_only [[UserInputBroker], [UserInputRequest], [UserInputResponse]] from "./user-input.ts");
        section();
        item(AgentMode);
        item(AgentRunCommon);
        item(BasicAgentOptions);
        item(DeepAgentOptions);
        item(HumanInLoopAgentOptions);
        item(RunAgentOptions);
        item(CompletionSubmission);
        item(AgentRunOutcome);
        item(AgentModeStartEvent);
        item(UserInputRequestEvent);
        item(UserInputResponseEvent);
        item(AgentModeEndEvent);
        item(AssistantReplacementEvent);
        item(AgentRunEvent);
        item(DeepState);
    }
}
