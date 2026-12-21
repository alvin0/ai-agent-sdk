//! Core contract schema for `internal/rust-runtime/index.ts`.

use crate::public_types::*;
schema_ref!(host ArrayBufferLike => "ArrayBufferLike");
schema_ref!(host RustRuntime => "RustRuntime");

literals! {
    internal named RustBackend {
        Native => "native",
        Wasm => "wasm",
    }
}

union! {
    internal inline data NativeContextEncoderResultUnion {
        String(String),
        Undefined(Undefined),
    }
}

alias! {
    internal NativeContextEncoder = JsFn<(Arg<symbols::Bytes, ArrayBufferLike>,), NativeContextEncoderResultUnion>;
}

record! {
    internal named host Selection {
        readonly backend: RustBackend => "backend";
        readonly binding: RustRuntime => "binding";
        readonly run_profiles: String => "runProfiles";
        readonly persistent: RustRuntime => "persistent", "Option::is_none";
        readonly encode_native_context: NativeContextEncoder => "encodeNativeContext", "Option::is_none";
    }
}

publish_schema! {
    emit {
        link(type_only [[RustRuntime]] from "./core-bindings.generated.js");
        star("./core-bindings.generated.js");
        link(type_export [[EmbeddingActivation], [EmbeddingBatchCredit], [EmbeddingBatchPlanner],
            [EmbeddingHandleCache], [EmbeddingLimiter], [EmbeddingTopology]] from "./embedding-policy.ts");
        link(type_export [[SessionInputAdmission]] from "./session.ts");
        link(type_export [[HistoryIndex]] from "./history.ts");
        link(type_export [[RustSyncDispatch], [RustTask]] from "./task.ts");
        item(RustBackend);
        item(NativeContextEncoder);
        item(Selection);
    }
}
