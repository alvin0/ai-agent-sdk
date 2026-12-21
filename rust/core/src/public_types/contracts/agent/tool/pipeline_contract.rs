//! Core contract schema for `agent/tool/pipeline-contract.ts`.

use crate::public_types::ContentBlock;
use crate::public_types::contracts::agent::tool::approval::ApprovalBroker;
use crate::public_types::contracts::agent::tool::approval::ApprovalRequest;
use crate::public_types::contracts::agent::tool::definition::ToolCallPosition;
use crate::public_types::contracts::agent::tool::definition::ToolDefinition;
use crate::public_types::contracts::agent::tool::definition::ToolExecutionMode;
use crate::public_types::contracts::agent::tool::definition::ToolExecutionResult;
use crate::public_types::contracts::agent::tool::definition::ToolFailure;
use crate::public_types::contracts::logging::types::SdkLogger;
use crate::public_types::*;
schema_ref!(brand ToolCallId [ToolCallId] => "ToolCallId");
projected_ref!(JsonObject => "JsonObject" = Obj);
schema_ref!(host ToolCatalog => "ToolCatalog");

record! {
    exported named data ToolCallRequest {
        readonly call_id: ToolCallId => "callId";
        readonly tool_name: String => "toolName";
        readonly raw_arguments: String => "rawArguments";
    }
}

union! {
    internal inline host ToolCallContextToolUnion {
        ToolDefinition(Box<Bare<ToolDefinition, symbols::ToolDefinition>>),
        Undefined(Undefined),
    }
}

record! {
    exported named host ToolCallContext extends [ToolCallPosition] flatten [base: ToolCallPosition] {
        readonly call_id: ToolCallId => "callId";
        #[doc = "Set only when a program tool made this call: the outer call's ID. Lets a"]
        #[doc = "policy or durable journal scope decisions and operation IDs to programs."]
        readonly parent_call_id: ToolCallId => "parentCallId", "Option::is_none";
        readonly tool_name: String => "toolName";
        readonly tool: ToolCallContextToolUnion => "tool";
        readonly raw_arguments: String => "rawArguments";
        readonly replace_args: JsFn<(Arg<symbols::Args, Unknown>,), Void> => "replaceArgs", "Option::is_none";
        readonly args: Unknown => "args";
        readonly signal: AbortSignal => "signal";
        readonly logger: SdkLogger => "logger", "Option::is_none";
    }
}

literals! {
    internal inline PreToolDecisionAllowKindValue {
        Allow => "allow",
    }
}

record! {
    internal inline data PreToolDecisionAllowShape {
        mutable kind: PreToolDecisionAllowKindValue => "kind";
    }
}

literals! {
    internal inline PreToolDecisionDenyKindValue {
        Deny => "deny",
    }
}

literals! {
    internal inline PreToolDecisionDenyByValue {
        Hook => "hook",
        Interceptor => "interceptor",
    }
}

record! {
    internal inline data PreToolDecisionDenyShape {
        mutable kind: PreToolDecisionDenyKindValue => "kind";
        mutable reason: String => "reason";
        mutable by: PreToolDecisionDenyByValue => "by", "Option::is_none";
    }
}

literals! {
    internal inline PreToolDecisionAskKindValue {
        Ask => "ask",
    }
}

record! {
    internal inline data PreToolDecisionAskShape {
        mutable kind: PreToolDecisionAskKindValue => "kind";
        mutable reason: String => "reason", "Option::is_none";
    }
}

union! {
    exported named data PreToolDecision {
        Allow(Box<PreToolDecisionAllowShape>),
        Deny(Box<PreToolDecisionDenyShape>),
        Ask(Box<PreToolDecisionAskShape>),
    }
}

literals! {
    internal inline PostToolDecisionAcceptKindValue {
        Accept => "accept",
    }
}

record! {
    internal inline data PostToolDecisionAcceptShape {
        mutable kind: PostToolDecisionAcceptKindValue => "kind";
    }
}

literals! {
    internal inline PostToolDecisionReplaceKindValue {
        Replace => "replace",
    }
}

record! {
    internal inline data PostToolDecisionReplaceShape {
        mutable kind: PostToolDecisionReplaceKindValue => "kind";
        mutable content: ReadonlyArray<ContentBlock> => "content";
        mutable meta: JsonObject => "meta", "Option::is_none";
    }
}

literals! {
    internal inline PostToolDecisionBlockKindValue {
        Block => "block",
    }
}

record! {
    internal inline data PostToolDecisionBlockShape {
        mutable kind: PostToolDecisionBlockKindValue => "kind";
        mutable feedback: ReadonlyArray<ContentBlock> => "feedback";
        mutable code: String => "code", "Option::is_none";
    }
}

union! {
    exported named data PostToolDecision {
        Accept(Box<PostToolDecisionAcceptShape>),
        Replace(Box<PostToolDecisionReplaceShape>),
        Block(Box<PostToolDecisionBlockShape>),
    }
}

literals! {
    internal inline ToolInterceptorPermissionResultValueDecisionValue {
        Allow => "allow",
        Deny => "deny",
        Abort => "abort",
    }
}

record! {
    internal inline data ToolInterceptorPermissionResultValueShape {
        mutable decision: ToolInterceptorPermissionResultValueDecisionValue => "decision", "Option::is_none";
        mutable reason: String => "reason", "Option::is_none";
        mutable updated_args: Unknown => "updatedArgs", "Option::is_none";
        mutable by: PreToolDecisionDenyByValue => "by", "Option::is_none";
    }
}

literals! {
    internal inline ToolInterceptorDeniedByValue {
        Hook => "hook",
        Interceptor => "interceptor",
        Approver => "approver",
    }
}

record! {
    exported named host ToolInterceptor {
        readonly name: String => "name";
        readonly rewrites_arguments: JsFn<(Arg<symbols::Call, ToolCallContext>,), bool> =>
            "rewritesArguments", "Option::is_none";
        #[doc = "Answer an approval request. Each policy can veto, and replacing the arguments clears"]
        #[doc = "earlier approvals."]
        readonly permission: JsFn<(Arg<symbols::Call, ToolCallContext>, OptArg<symbols::Reason, String>,),
            Promise<ToolInterceptorPermissionResultValueShape>> => "permission", "Option::is_none";
        readonly denied: JsFn<(Arg<symbols::Call, ToolCallContext>, Arg<symbols::Reason, String>,
            Arg<symbols::By, ToolInterceptorDeniedByValue>,), Promise<Void>> => "denied", "Option::is_none";
        readonly before: JsFn<(Arg<symbols::Call, ToolCallContext>, Arg<symbols::Next, JsFn<(),
            Promise<PreToolDecision>>>,), Promise<PreToolDecision>> => "before", "Option::is_none";
        readonly around: JsFn<(Arg<symbols::Call, ToolCallContext>, Arg<symbols::Next, JsFn<(),
            Promise<ToolExecutionResult>>>,), Promise<ToolExecutionResult>> => "around", "Option::is_none";
        readonly after: JsFn<(Arg<symbols::Call, ToolCallContext>, Arg<symbols::Result2,
            ToolExecutionResult>, Arg<symbols::Next, JsFn<(), Promise<PostToolDecision>>>,),
            Promise<PostToolDecision>> => "after", "Option::is_none";
    }
}

union! {
    internal inline data DispatchToolCallOptionsPublicErrorsOnlyUnion {
        Boolean(bool),
        Undefined(Undefined),
    }
}

union! {
    internal inline host DispatchToolCallOptionsOnApprovalRequestResultUnion {
        Promise(Promise<Void>),
        Void(Void),
    }
}

literals! {
    internal inline DispatchToolCallOptionsOnApprovalSettledStatusValue {
        Success => "success",
        Error => "error",
        Aborted => "aborted",
    }
}

record! {
    exported named host DispatchToolCallOptions {
        readonly catalog: ToolCatalog => "catalog";
        readonly call: ToolCallRequest => "call";
        readonly position: ToolCallPosition => "position";
        readonly signal: AbortSignal => "signal";
        #[doc = "Limit exception details to explicitly model-facing errors at a remote boundary."]
        readonly public_errors_only: DispatchToolCallOptionsPublicErrorsOnlyUnion => "publicErrorsOnly",
            "Option::is_none";
        readonly logger: SdkLogger => "logger", "Option::is_none";
        readonly interceptors: ReadonlyArray<ToolInterceptor> => "interceptors", "Option::is_none";
        readonly approvals: ApprovalBroker => "approvals", "Option::is_none";
        #[doc = "Maximum wait after a timed-out in-process tool ignores cancellation."]
        readonly teardown_timeout_ms: f64 => "teardownTimeoutMs", "Option::is_none";
        #[doc = "Timeout used when the tool definition does not declare one."]
        readonly default_timeout_ms: f64 => "defaultTimeoutMs", "Option::is_none";
        #[doc = "Called immediately before an approval broker is awaited."]
        readonly on_approval_request: JsFn<(Arg<symbols::Request, ApprovalRequest>,),
            DispatchToolCallOptionsOnApprovalRequestResultUnion> => "onApprovalRequest", "Option::is_none";
        readonly on_approval_settled: JsFn<(Arg<symbols::Status,
            DispatchToolCallOptionsOnApprovalSettledStatusValue>, OptArg<symbols::Error, Unknown>,), Void> =>
            "onApprovalSettled", "Option::is_none";
        #[doc = "The outer program call, when this call is a program's child."]
        readonly parent_call_id: ToolCallId => "parentCallId", "Option::is_none";
    }
}

record! {
    exported named host PreparedToolCall {
        readonly options: DispatchToolCallOptions => "options";
        readonly context: ToolCallContext => "context";
        readonly argument_failure: ToolFailure => "argumentFailure", "Option::is_none";
        readonly mode: ToolExecutionMode => "mode";
    }
}

record! {
    exported named host AuthorizedToolCall extends [PreparedToolCall] flatten [base: PreparedToolCall] {
        readonly tool: Bare<ToolDefinition, symbols::ToolDefinition> => "tool";
    }
}

literals! {
    internal inline AuthorizationOutcomeAuthorizedKindValue {
        Authorized => "authorized",
    }
}

record! {
    internal inline host AuthorizationOutcomeAuthorizedShape {
        readonly kind: AuthorizationOutcomeAuthorizedKindValue => "kind";
        readonly call: AuthorizedToolCall => "call";
    }
}

literals! {
    internal inline AuthorizationOutcomeFinalKindValue {
        Final => "final",
    }
}

record! {
    internal inline data AuthorizationOutcomeFinalShape {
        readonly kind: AuthorizationOutcomeFinalKindValue => "kind";
        readonly result: ToolExecutionResult => "result";
    }
}

union! {
    exported named host AuthorizationOutcome {
        Authorized(Box<AuthorizationOutcomeAuthorizedShape>),
        Final(Box<AuthorizationOutcomeFinalShape>),
    }
}

publish_schema! {
    emit_imports {
        link(type_only [[ContentBlock]] from "../../message/index.ts");
        link(type_only [[ToolCallId], [JsonObject]] from "../../primitives/index.ts");
        link(type_only [[ApprovalBroker], [ApprovalRequest]] from "./approval.ts");
        link(type_only [[ToolCallPosition], [ToolDefinition], [ToolExecutionMode], [ToolExecutionResult],
            [ToolFailure]] from "./definition.ts");
        link(type_only [[ToolCatalog]] from "./registry.ts");
        link(type_only [[SdkLogger]] from "../../logging/types.ts");
        link(type_only [[ProgramWaits]] from "./program-waits.ts");
    }
}

publish_schema! {
    emit_types {
        item(ToolCallRequest);
        item(ToolCallContext);
        item(PreToolDecision);
        item(PostToolDecision);
        item(ToolInterceptor);
        item(DispatchToolCallOptions);
        item(PreparedToolCall);
        item(AuthorizedToolCall);
        item(AuthorizationOutcome);
    }
}
