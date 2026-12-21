//! Core contract schema for `agent/tool/definition.ts`.

use crate::public_types::ContentBlock;
use crate::public_types::contracts::agent::tool::nested::NestedToolDescriptor;
use crate::public_types::contracts::contract::tool::ToolSchema;
use crate::public_types::contracts::logging::types::SdkLogger;
use crate::public_types::*;
schema_ref!(brand ToolCallId [ToolCallId] => "ToolCallId");
projected_ref!(JsonObject => "JsonObject" = Obj);

inline_generic_record! {
    host ReadonlyToolBehaviorSourceShape<Args, Result> {
        method bivariance_hack: JsFn<(RestArg<symbols::Args, Args>,), Result> => "bivarianceHack";
    }
}

literals! {
    internal inline ReadonlyToolBehaviorKeyValue {
        BivarianceHack => "bivarianceHack",
    }
}

generic_alias! {
    internal ReadonlyToolBehavior<Args (Args2) [ReadonlyArray<Unknown>] [], Result (Result) [] []> =
        Index<Inline<ReadonlyToolBehaviorSourceShape<Args, Result>>, ReadonlyToolBehaviorKeyValue>;
}

record! {
    #[doc = "Where a tool call sits in the run, for logging and diagnostics."]
    exported named data ToolCallPosition {
        readonly run_id: String => "runId", "Option::is_none";
        readonly conversation_id: String => "conversationId", "Option::is_none";
        #[doc = "1-based turn number within the conversation."]
        readonly turn: f64 => "turn";
        #[doc = "1-based step number within the turn."]
        readonly step: f64 => "step";
    }
}

union! {
    internal inline data ToolRunContextAddContextContentUnion {
        String(String),
        TypeOperator(ReadonlyArray<ContentBlock>),
    }
}

record! {
    #[doc = "What a tool body receives besides its arguments."]
    exported named host ToolRunContext extends [ToolCallPosition] flatten [base: ToolCallPosition] {
        #[doc = "Provider-issued id of this call."]
        readonly call_id: ToolCallId => "callId";
        #[doc = "The tool's own name, so shared helpers can report which tool called them."]
        readonly tool_name: String => "toolName";
        #[doc = "Cancellation for this call."]
        #[doc = ""]
        #[doc = "A tool that declares `timeoutMs` is ASSERTING that it forwards this signal;"]
        #[doc = "the timeout is cooperative and cannot interrupt code that ignores it."]
        readonly signal: AbortSignal => "signal";
        #[doc = "Always present on AgentRuntime execution paths; optional for legacy callers."]
        readonly logger: SdkLogger => "logger", "Option::is_none";
        #[doc = "End the turn after this batch of tool calls commits."]
        #[doc = ""]
        #[doc = "For a tool that IS the answer — submitting a final result, handing off to a"]
        #[doc = "human. The loop still commits every call in the current batch first, so a"]
        #[doc = "parallel sibling's work is never discarded."]
        method conclude_turn: JsFn<(), Void> => "concludeTurn";
        #[doc = "Inject extra context for the next step, beyond this call's result."]
        #[doc = ""]
        #[doc = "The blocks become a user message the model sees on the following request. Use"]
        #[doc = "it for information the model needs but did not ask for — a reminder that it"]
        #[doc = "has repeated itself, a warning that a file changed underneath it."]
        method add_context: JsFn<(Arg<symbols::Content, ToolRunContextAddContextContentUnion>,), Void> => "addContext";
    }
}

literals! {
    #[doc = "How a tool call may be scheduled relative to its siblings."]
    #[doc = ""]
    #[doc = "Both reference implementations default to `exclusive` and require an explicit"]
    #[doc = "opt-in, because the failure mode of guessing wrong is silent data corruption"]
    #[doc = "from two tools mutating the same state, not a visible error."]
    exported named ToolExecutionMode {
        Parallel => "parallel",
        Exclusive => "exclusive",
    }
}

generic_record! {
    #[doc = "A tool the model can call."]
    exported named host ToolDefinition<Args (Args2) [] [Unknown]> extends [ToolSchema] flatten [base: ToolSchema] {
        #[doc = "Validate raw arguments before execute runs. Throwing produces INVALID_ARGUMENTS."]
        readonly parse: ReadonlyToolBehavior<Tuple<(TupleLabel<symbols::Raw, Unknown>,), false>, Args> =>
            "parse", "Option::is_none";
        #[doc = "Do the work."]
        #[doc = "@param args - validated arguments."]
        #[doc = "@param ctx - call identity, cancellation, and the side channels."]
        #[doc = "@returns a lossless-JSON value, or nothing."]
        readonly execute: ReadonlyToolBehavior<Tuple<(TupleLabel<symbols::Args, Args>,
            TupleLabel<symbols::Ctx, ToolRunContext>,), false>, Either<Promise<Either<JsonValue, Void>>,
            Either<JsonValue, Void>>> => "execute";
        #[doc = "Turn the returned value into what the model reads."]
        #[doc = ""]
        #[doc = "Defaults to {@link renderJsonValue}: a string is passed through verbatim,"]
        #[doc = "anything else is pretty-printed JSON. Override to give the model prose, or to"]
        #[doc = "return an image block."]
        readonly render: ReadonlyToolBehavior<Tuple<(TupleLabel<symbols::Value, Either<JsonValue,
            Undefined>>, TupleLabel<symbols::Args, Args>,), false>, ReadonlyArray<ContentBlock>> => "render",
            "Option::is_none";
        #[doc = "Discard the raw return value after rendering, so inline media follows content retention."]
        readonly omit_result_value: Bool<true> => "omitResultValue", "Option::is_none";
        #[doc = "Metadata for a UI, kept out of what the model sees."]
        #[doc = ""]
        #[doc = "Must be lossless JSON — it is persisted with the result."]
        readonly meta: ReadonlyToolBehavior<Tuple<(TupleLabel<symbols::Value, Either<JsonValue, Undefined>>,
            TupleLabel<symbols::Args, Args>,), false>, Either<JsonObject, Undefined>> => "meta", "Option::is_none";
        #[doc = "Wall-clock bound for one call, enforced cooperatively."]
        #[doc = ""]
        #[doc = "NEVER sent to the model. Declaring it is a promise that {@link execute}"]
        #[doc = "forwards `ctx.signal`, because the pipeline aborts the signal and waits — it"]
        #[doc = "does not abandon the promise, since an orphaned tool would keep mutating state"]
        #[doc = "behind the loop's back."]
        readonly timeout_ms: f64 => "timeoutMs", "Option::is_none";
        #[doc = "The call waits for a person, not for work. The turn's `maxToolDurationMs`"]
        #[doc = "(sized for tools) does not bound it; only its own `timeoutMs`, when set,"]
        #[doc = "and the run's cancellation do. A person may reasonably take longer to"]
        #[doc = "answer than any tool should take to run."]
        readonly awaits_person: Bool<true> => "awaitsPerson", "Option::is_none";
        #[doc = "Whether this call may run alongside its siblings."]
        #[doc = ""]
        #[doc = "Fail-closed: only an exact `true` opts in. A throwing or absent classifier"]
        #[doc = "means `exclusive`. Return `true` only when the call cannot observe or mutate"]
        #[doc = "state another concurrent call touches — a pure read of an immutable source"]
        #[doc = "qualifies, \"probably fine\" does not."]
        readonly is_concurrency_safe: ReadonlyToolBehavior<Tuple<(TupleLabel<symbols::Args, Args>,), false>,
            bool> => "isConcurrencySafe", "Option::is_none";
        #[doc = "Exempt this tool from the turn's tool-call budget and its loop guards."]
        #[doc = ""]
        #[doc = "For the calls that END work rather than do it: submitting a final result,"]
        #[doc = "asking the user a blocking question, handing a task to another agent. A"]
        #[doc = "budget exists to stop exploration, and a spent budget that also blocks the"]
        #[doc = "only remaining useful action leaves the model with no legal move — the run"]
        #[doc = "then dies mid-plan instead of finishing. Both reference harnesses avoid"]
        #[doc = "that by never failing a call for a limit at all; this flag is the narrow"]
        #[doc = "version of the same rule."]
        #[doc = ""]
        #[doc = "Exempt calls still count toward the RUN-level ledger limits, so this"]
        #[doc = "cannot be used to escape accounting — only to reach a terminal action."]
        readonly budget_exempt: Bool<true> => "budgetExempt", "Option::is_none";
        #[doc = "Progress/reporting only: calling this tool does not invalidate an accepted"]
        #[doc = "deep-mode completion submission. Examples include updating a visible todo"]
        #[doc = "list after the work has been verified. Never set this for tools that edit"]
        #[doc = "work, obtain new evidence, delegate, or change the user's requirements."]
        #[doc = "This is independent of budgetExempt and is never sent to the model."]
        readonly completion_exempt: Bool<true> => "completionExempt", "Option::is_none";
        #[doc = "Estimated tokens of text this tool's result may put in front of the model."]
        #[doc = ""]
        #[doc = "For a tool that knows its own shape: a file reader can ask for room a"]
        #[doc = "one-line status check has no use for. The turn's budget still applies, and"]
        #[doc = "the STRICTER of the two wins — Codex resolves a model-requested"]
        #[doc = "`max_output_tokens` against its deployment policy the same way — so this"]
        #[doc = "can lower a tool's share but never raise it past what the host allows."]
        #[doc = ""]
        #[doc = "Never sent to the model."]
        readonly max_output_tokens: f64 => "maxOutputTokens", "Option::is_none";
        #[doc = "Experimental: JSON Schema of the structured value this tool returns."]
        #[doc = ""]
        #[doc = "Read only by programs that call tools (see `experimentalPrograms`), which"]
        #[doc = "validate a child's value against it before using it. Never sent to the"]
        #[doc = "provider. Without it, a program receives the value marked as unchecked."]
        readonly experimental_output_schema: JsonObject => "experimentalOutputSchema", "Option::is_none";
        readonly experimental_program_context: JsFn<(Arg<symbols::Catalog,
            ReadonlyArray<NestedToolDescriptor>>,), Either<String, Undefined>> =>
            "experimentalProgramContext", "Option::is_none";
    }
}

record! {
    #[doc = "A tool call that succeeded."]
    exported named data ToolSuccess {
        readonly is_error: Bool<false> => "isError";
        #[doc = "The raw value the body returned; omitted when post-policy replaces the result."]
        readonly value: JsonValue as Either<JsonValue, Undefined> => "value", "Option::is_none", required;
        #[doc = "What the model reads."]
        readonly content: ReadonlyArray<ContentBlock> => "content";
        #[doc = "UI metadata, never shown to the model."]
        readonly meta: JsonObject => "meta", "Option::is_none";
        #[doc = "Extra context requested via `ctx.addContext`."]
        readonly additional_context: ReadonlyArray<ContentBlock> => "additionalContext", "Option::is_none";
        #[doc = "Set when the tool called `ctx.concludeTurn()`."]
        readonly concludes_turn: Bool<true> => "concludesTurn", "Option::is_none";
    }
}

record! {
    internal inline data ToolFailureErrorShape {
        readonly message: String => "message";
        readonly code: String => "code";
    }
}

record! {
    #[doc = "A tool call that failed."]
    exported named data ToolFailure {
        readonly is_error: Bool<true> => "isError";
        readonly error: ToolFailureErrorShape => "error";
        #[doc = "What the model reads — the failure, phrased for the model."]
        readonly content: ReadonlyArray<ContentBlock> => "content";
        readonly meta: JsonObject => "meta", "Option::is_none";
        readonly additional_context: ReadonlyArray<ContentBlock> => "additionalContext", "Option::is_none";
        #[doc = "Typed `never`: a failure must not be able to end the turn."]
        #[doc = ""]
        #[doc = "Otherwise a denied or crashed tool could silently stop work the user asked"]
        #[doc = "for, which is the opposite of what a failure should do."]
        readonly concludes_turn: Never => "concludesTurn", "Option::is_none";
    }
}

union! {
    #[doc = "The outcome of one tool call."]
    exported named data ToolExecutionResult {
        ToolSuccess(Box<ToolSuccess>),
        ToolFailure(Box<ToolFailure>),
    }
}

publish_schema! {
    emit {
        link(type_only [[NestedToolDescriptor]] from "./nested.ts");
        link(type_only [[ToolSchema]] from "../../contract/index.ts");
        link(type_only [[ContentBlock]] from "../../message/index.ts");
        link(type_only [[ToolCallId]] from "../../primitives/index.ts");
        link(type_only [[JsonObject], [JsonValue]] from "../../primitives/index.ts");
        link(type_only [[SdkLogger]] from "../../logging/types.ts");
        section();
        item(ReadonlyToolBehavior<Parameter<symbols::Args2>, Parameter<symbols::Result>>);
        item(ToolCallPosition);
        item(ToolRunContext);
        item(ToolExecutionMode);
        item(ToolDefinition<Parameter<symbols::Args2>>);
        item(ToolSuccess);
        item(ToolFailure);
        item(ToolExecutionResult);
    }
}
