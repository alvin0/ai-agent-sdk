use super::super::super::*;
use super::super::provider_http::transport_session_types::HttpTransportRequestInput;
use super::super::provider_http::transport_session_types::PreparedWireBody;

external! { host ModelAdapter => TypeModelAdapter }
external! { data ResolvedTransportLimits => TypeResolvedTransportLimits }
external! { host Response => TypeResponse }

alias! {
    exported Callback = JsFn<(Arg<symbols::Payload, Unknown>, Arg<symbols::Signal, AbortSignal>), Unknown>;
}

record! {
    internal named host RustHostOptions {
        readonly fetch: ValueQuery<symbols::ValueFetch> => "fetch";
        readonly prepared_body: Obj => "preparedBody", "Option::is_none";
        readonly take_body: JsFn<(Arg<symbols::Response, Response>,), bool> => "takeBody", "Option::is_none";
        readonly callbacks: ReadonlyMap<String, Callback> => "callbacks";
        readonly response_headers:
            JsFn<
                (Arg<symbols::Response, Response>,),
                Vec<Tuple2<String, String>>,
            > => "responseHeaders", "Option::is_none";
    }
}

record! {
    internal inline host RunRustTaskOptionsProviderFailureResult {
        mutable code: String => "code";
        mutable status: f64 => "status", "Option::is_none";
    }
}

record! {
    internal named host RunRustTaskOptions {
        readonly signal: AbortSignal => "signal";
        readonly settle_after_abort: Bool<true> => "settleAfterAbort";
        readonly consumer_return_reason: Obj => "consumerReturnReason";
        readonly provider_failure:
            JsFn<(Arg<symbols::Error, Unknown>,), RunRustTaskOptionsProviderFailureResult> => "providerFailure";
        readonly rehydrate_error:
            JsFn<
                (
                    Arg<symbols::Error, Unknown>,
                    Arg<symbols::ResolveHandle, JsFn<(Arg<symbols::Value, Unknown>,), Unknown>>,
                ),
                Unknown,
            > => "rehydrateError";
    }
}

record! {
    internal inline host RuntimeFamily {
        method policy:
            GenericFn<
                symbols::T,
                Unconstrained,
                (
                    Arg<symbols::Operation, String>,
                    Arg<symbols::Input, Unknown>,
                    Arg<symbols::Effects, Record<String, JsFn<(Arg<symbols::Input, Any>,), Unknown>>>,
                ),
                Parameter<symbols::T>,
            > => "policy";
    }
}

literals! {
    internal inline RuntimeAdapterResultListKey {
        ListModels => "listModels",
    }
}

literals! {
    internal inline RuntimeAdapterResultResolveKey {
        ResolveModel => "resolveModel",
    }
}

literals! {
    internal inline RuntimeAdapterResultPrepareKey {
        PrepareCall => "prepareCall",
    }
}

literals! {
    internal inline RuntimeAdapterResultStreamKey {
        Stream => "stream",
    }
}

record! {
    internal inline host RuntimeAdapterResult {
        mutable list: Index<ModelAdapter, RuntimeAdapterResultListKey> => "list";
        mutable resolve: Index<ModelAdapter, RuntimeAdapterResultResolveKey> => "resolve";
        mutable prepare: Index<ModelAdapter, RuntimeAdapterResultPrepareKey> => "prepare";
        mutable stream: Index<ModelAdapter, RuntimeAdapterResultStreamKey> => "stream";
    }
}

literals! {
    internal inline RuntimeOperateHostArgument2 {
        Callbacks => "callbacks",
    }
}

record! {
    exported named host Runtime {
        mutable plain_data: Obj => "plainData";
        method catalog: JsFn<(Arg<symbols::Args, Vec<Unknown>>,), Unknown> => "catalog";
        method glue:
            JsFn<
                (Arg<symbols::Method, String>, Arg<symbols::Args, Vec<Unknown>>, Arg<symbols::Hooks, Obj>),
                Unknown,
            > => "glue";
        mutable family: RuntimeFamily => "family";
        method adapter:
            JsFn<
                (Arg<symbols::Receiver, Obj>, Arg<symbols::Prototype, Obj>, Arg<symbols::Platform, Obj>),
                RuntimeAdapterResult,
            > => "adapter";
        method operate:
            JsFn<
                (
                    Arg<symbols::Input, Unknown>,
                    Arg<symbols::Host, Pick<RustHostOptions, RuntimeOperateHostArgument2>>,
                    Arg<symbols::Options, OperationControls>,
                    OptArg<symbols::Stream, bool>,
                ),
                Unknown,
            > => "operate";
        method stream:
            JsFn<
                (
                    Arg<symbols::Input, Unknown>,
                    Arg<symbols::Host, RustHostOptions>,
                    Arg<symbols::Options, RunRustTaskOptions>,
                ),
                AsyncIterable<Unknown>,
            > => "stream";
        method json:
            JsFn<
                (
                    Arg<symbols::Input, Unknown>,
                    Arg<symbols::Host, RustHostOptions>,
                    Arg<symbols::Options, RunRustTaskOptions>,
                ),
                Promise<Unknown>,
            > => "json";
    }
}

literals! {
    internal inline OperationControlsShapePart1Argument1Argument2 {
        Signal => "signal",
        RehydrateError => "rehydrateError",
    }
}

record! {
    internal inline host OperationControlsShapePart2 {
        mutable settle_after_abort: bool => "settleAfterAbort", "Option::is_none";
    }
}

alias! {
    internal OperationControls =
        And<
            Partial<Pick<RunRustTaskOptions, OperationControlsShapePart1Argument1Argument2>>,
            OperationControlsShapePart2,
        >;
}

literals! {
    internal inline WireBodyShapeArgument2 {
        Value => "value",
        Encoded => "encoded",
    }
}

alias! {
    internal WireBody = Pick<PreparedWireBody, WireBodyShapeArgument2>;
}

literals! {
    internal inline OpenBridgeInputShapePart1Argument2 {
        Body => "body",
        ErrorCode => "errorCode",
    }
}

record! {
    internal inline host OpenBridgeInputShapePart2 {
        mutable body:
            Either<
                WireBody,
                Paren<JsFn<(Arg<symbols::Signal, AbortSignal>,), Either<WireBody, Promise<WireBody>>>>,
            > => "body";
        mutable error_code:
            JsFn<
                (Arg<symbols::Status, f64>, Arg<symbols::Detail, String>),
                Either<String, Undefined>,
            > => "errorCode", "Option::is_none";
        mutable prepared_body: Obj => "preparedBody", "Option::is_none";
        mutable logged_body: JsFn<(), Unknown> => "loggedBody", "Option::is_none";
        mutable release_serialized_body: JsFn<(), Void> => "releaseSerializedBody", "Option::is_none";
    }
}

alias! {
    exported OpenBridgeInput =
        And<Omit<HttpTransportRequestInput, OpenBridgeInputShapePart1Argument2>, OpenBridgeInputShapePart2>;
}

record! {
    internal inline data BridgePipelineLimits {
        mutable max_events: f64 => "maxEvents";
        mutable max_event_chars: f64 => "maxEventChars";
        mutable idle_timeout_ms: f64 => "idleTimeoutMs", "Option::is_none";
    }
}

record! {
    exported named data BridgePipeline {
        mutable raw: Bool<true> => "raw", "Option::is_none";
        mutable json: Bool<true> => "json", "Option::is_none";
        mutable log_response: bool => "logResponse", "Option::is_none";
        mutable codec: Unknown => "codec", "Option::is_none";
        mutable limits: BridgePipelineLimits => "limits", "Option::is_none";
    }
}

record! {
    exported named host OpenBridge {
        mutable host: RustHostOptions => "host";
        mutable plan: Unknown => "plan";
        mutable task_options: RunRustTaskOptions => "taskOptions";
        mutable limits: ResolvedTransportLimits => "limits";
        readonly response: Either<Response, Undefined> => "response";
        mutable signal: AbortSignal => "signal";
        method close: JsFn<(), Promise<Void>> => "close";
    }
}

literals! {
    internal inline ResolvingBridgeBase1Argument2 {
        Host => "host",
        TaskOptions => "taskOptions",
        Close => "close",
    }
}

record! {
    internal inline host ResolvingBridgePlan {
        mutable setup: Bool<true> => "setup";
    }
}

record! {
    exported named host ResolvingBridge
        extends [Pick<OpenBridge, ResolvingBridgeBase1Argument2>]
        flatten [base: Pick<OpenBridge, ResolvingBridgeBase1Argument2>] {
        mutable plan: ResolvingBridgePlan => "plan";
        mutable display_name: String => "displayName";
    }
}

record! {
    internal inline data LogPayloadShapePart2 {
        mutable timestamp_ms: f64 => "timestampMs";
    }
}

alias! {
    exported LogPayload = And<LogPayloadShapePart2, Record<String, Unknown>>
        as And<Record<String, Unknown>, LogPayloadShapePart2>;
}

publish! {
    emit_0
    imports [
        type_only [[ModelAdapter]] from "@alvin0/ai-agent-sdk-core";
        type_only [[ResolvedTransportLimits]] from "./limits.ts";
        type_only [[HttpTransportRequestInput], [PreparedWireBody]] from "./session-types.ts";
    ]
    items [
        Callback,
        RustHostOptions,
        RunRustTaskOptions,
        Runtime,
        OperationControls,
        WireBody,
        OpenBridgeInput,
        BridgePipeline,
        OpenBridge,
        ResolvingBridge,
        LogPayload,
    ]
}

pub mod symbols {
    symbols! {
        Args => "args",
        Detail => "detail",
        Effects => "effects",
        Error => "error",
        Hooks => "hooks",
        Host => "host",
        Input => "input",
        Method => "method",
        Operation => "operation",
        Options => "options",
        Payload => "payload",
        Platform => "platform",
        Prototype => "prototype",
        Receiver => "receiver",
        ResolveHandle => "resolveHandle",
        Response => "response",
        Signal => "signal",
        Status => "status",
        Stream => "stream",
        T => "T",
        TypeModelAdapter => "ModelAdapter",
        TypeResolvedTransportLimits => "ResolvedTransportLimits",
        TypeResponse => "Response",
        Value => "value",
        ValueFetch => "fetch",
    }
}
