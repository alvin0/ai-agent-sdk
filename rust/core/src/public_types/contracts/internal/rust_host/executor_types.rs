//! Core contract schema for `internal/rust-host/executor-types.ts`.

use crate::public_types::*;

union! {
    internal inline host RustErrorCallbackResultUnion {
        Unknown(Unknown),
        Promise(Promise<Unknown>),
    }
}

alias! {
    exported RustErrorCallback = JsFn<(Arg<symbols::Payload, Unknown>, Arg<symbols::Signal, AbortSignal>,
        Arg<symbols::Resolve, JsFn<(Arg<symbols::Value, Unknown>,), Unknown>>,), RustErrorCallbackResultUnion>;
}

record! {
    internal inline data RunRustTaskOptionsProviderFailureResultShape {
        mutable code: String => "code";
        mutable status: f64 => "status", "Option::is_none";
    }
}

union! {
    internal inline data RunRustTaskOptionsDescribeCallbackErrorResultUnion {
        Record(Box<Record<String, Unknown>>),
        Undefined(Undefined),
    }
}

union! {
    internal inline host RunRustTaskOptionsOnEmitResultUnion {
        Unknown(Unknown),
        Promise(Promise<Unknown>),
    }
}

record! {
    exported named host RunRustTaskOptions {
        mutable signal: AbortSignal => "signal", "Option::is_none";
        #[doc = "Allow an aborted provider task to run its accounting and observation effects."]
        mutable settle_after_abort: bool => "settleAfterAbort", "Option::is_none";
        mutable provider_failure: JsFn<(Arg<symbols::Error, Unknown>,),
            RunRustTaskOptionsProviderFailureResultShape> => "providerFailure", "Option::is_none";
        mutable consumer_return_reason: Unknown => "consumerReturnReason", "Option::is_none";
        mutable rehydrate_error: JsFn<(Arg<symbols::Error, Unknown>, Arg<symbols::ResolveHandle,
            JsFn<(Arg<symbols::Value, Unknown>,), Unknown>>,), Unknown> => "rehydrateError", "Option::is_none";
        mutable error_details: JsFn<(Arg<symbols::Error, Unknown>,), Obj> => "errorDetails", "Option::is_none";
        mutable rehydrate_unhandled_error: JsFn<(Arg<symbols::Error, Unknown>,), Unknown> =>
            "rehydrateUnhandledError", "Option::is_none";
        mutable decode_result: JsFn<(Arg<symbols::Value, Unknown>, Arg<symbols::ResolveHandle,
            JsFn<(Arg<symbols::Value, Unknown>,), Unknown>>,), Unknown> => "decodeResult", "Option::is_none";
        mutable opaque_errors: bool => "opaqueErrors", "Option::is_none";
        #[doc = "A callback that consumes its exception can keep it outside the task-wide error registry."]
        mutable capture_callback_error: JsFn<(Arg<symbols::Callback, String>, Arg<symbols::Error, Unknown>,),
            bool> => "captureCallbackError", "Option::is_none";
        #[doc = "Internal callbacks that consume Rust error handles while the registry is alive."]
        mutable error_callbacks: ReadonlyMap<String, RustErrorCallback> => "errorCallbacks", "Option::is_none";
        mutable describe_callback_error: JsFn<(Arg<symbols::Callback, String>, Arg<symbols::Error, Unknown>,
            ), RunRustTaskOptionsDescribeCallbackErrorResultUnion> => "describeCallbackError", "Option::is_none";
        mutable rehydrate_embedding_error: JsFn<(Arg<symbols::Error, Unknown>,), Unknown> =>
            "rehydrateEmbeddingError", "Option::is_none";
        mutable on_emit_one: JsFn<(Arg<symbols::Value, Unknown>, Arg<symbols::Acknowledge,
            JsFn<(Arg<symbols::Id, f64>,), Void>>, Arg<symbols::Id, f64>,), Void> => "onEmitOne", "Option::is_none";
        mutable on_emit_many: JsFn<(Arg<symbols::Values, Vec<Unknown>>, Arg<symbols::Acknowledge,
            JsFn<(Arg<symbols::Id, f64>,), Void>>, Arg<symbols::Id, f64>,), Void> => "onEmitMany", "Option::is_none";
        mutable on_emit: JsFn<(Arg<symbols::Value, Unknown>, Arg<symbols::Signal, AbortSignal>,),
            RunRustTaskOptionsOnEmitResultUnion> => "onEmit", "Option::is_none";
    }
}

publish_schema! {
    emit {
        item(RustErrorCallback);
        item(RunRustTaskOptions);
    }
}
