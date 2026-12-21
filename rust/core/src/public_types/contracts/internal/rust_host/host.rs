//! Core contract schema for `internal/rust-host/host.ts`.

use crate::public_types::contracts::internal::rust_runtime::task::RustSyncDispatch;
use crate::public_types::*;
schema_ref!(host ArrayBuffer => "ArrayBuffer");
projected_ref!(ByteArray => "Uint8Array" = Vec<u8>);
schema_ref!(host Response => "Response");

union! {
    internal inline host FetchRequestBodyUnion {
        Uint8Array(Box<Uint8Array<ArrayBuffer>>),
        Null(Null),
    }
}

record! {
    exported named host FetchRequest {
        mutable url: String => "url";
        mutable method: String => "method";
        mutable headers: Vec<Tuple<(String, String,), false>> => "headers";
        mutable body: FetchRequestBodyUnion => "body";
    }
}

union! {
    internal inline host RustBodyReadResultValueUnion {
        Uint8Array(Box<ByteArray>),
        Null(Null),
    }
}

union! {
    internal inline host RustBodyReadRunResultValueUnion {
        Uint8Array(Box<ByteArray>),
        Null(Null),
        Number(f64),
    }
}

record! {
    exported named host RustBody {
        method read: JsFn<(), Promise<RustBodyReadResultValueUnion>> => "read";
        method read_run: JsFn<(Arg<symbols::MaxEmpty, f64>,), Promise<RustBodyReadRunResultValueUnion>> =>
            "readRun", "Option::is_none";
        method cancel: JsFn<(Arg<symbols::Reason, Unknown>,), Void> => "cancel";
    }
}

union! {
    internal inline host RustResponseBodyUnion {
        RustBody(Box<RustBody>),
        Null(Null),
    }
}

record! {
    exported named host RustResponse {
        mutable status: f64 => "status";
        mutable headers: Vec<Tuple<(String, String,), false>> => "headers";
        mutable body: RustResponseBodyUnion => "body";
    }
}

union! {
    internal inline host RustCallbackResultUnion {
        Unknown(Unknown),
        Promise(Promise<Unknown>),
    }
}

alias! {
    exported RustCallback = JsFn<(Arg<symbols::Payload, Unknown>, Arg<symbols::Signal, AbortSignal>,),
        RustCallbackResultUnion>;
}

literals! {
    internal named LogLevel {
        Trace => "trace",
        Debug => "debug",
        Info => "info",
        Warn => "warn",
        Error => "error",
    }
}

union! {
    internal inline host RustHostCallResultUnion {
        Unknown(Unknown),
        Promise(Promise<Unknown>),
    }
}

record! {
    exported named host RustHost {
        readonly sync: RustSyncDispatch => "sync";
        method fetch: JsFn<(Arg<symbols::Request, FetchRequest>, Arg<symbols::Signal, AbortSignal>,),
            Promise<RustResponse>> => "fetch";
        method sleep: JsFn<(Arg<symbols::Ms, f64>, Arg<symbols::Signal, AbortSignal>,), Promise<Void>> => "sleep";
        method call: JsFn<(Arg<symbols::Callback, String>, Arg<symbols::Payload, Unknown>,
            Arg<symbols::Signal, AbortSignal>,), RustHostCallResultUnion> => "call";
    }
}

query!(TypeOfFetch = JsRef<symbols::Fetch> => "fetch");

union! {
    internal inline data RustHostOptionsUnrefTimersUnion {
        Boolean(bool),
        Undefined(Undefined),
    }
}

record! {
    exported named host RustHostOptions {
        mutable fetch: TypeOfFetch => "fetch", "Option::is_none";
        mutable unref_timers: RustHostOptionsUnrefTimersUnion => "unrefTimers", "Option::is_none";
        mutable preserve_response: bool => "preserveResponse", "Option::is_none";
        mutable on_cancel_body: JsFn<(Arg<symbols::Settlement, Promise<Void>>,), Void> => "onCancelBody",
            "Option::is_none";
        mutable take_body: JsFn<(Arg<symbols::Response, Response>,), bool> => "takeBody", "Option::is_none";
        mutable response_headers: JsFn<(Arg<symbols::Response, Response>,), Vec<Tuple<(String, String,),
            false>>> => "responseHeaders", "Option::is_none";
        mutable callbacks: ReadonlyMap<String, RustCallback> => "callbacks", "Option::is_none";
        mutable log: JsFn<(Arg<symbols::Level, LogLevel>, Arg<symbols::Message2, String>,), Void> => "log",
            "Option::is_none";
    }
}

alias! {
    internal Binding = GenericFn<symbols::T, Unconstrained, (Arg<symbols::Name, String>,
        RestArg<symbols::Args, Vec<Unknown>>,), Parameter<symbols::T>>;
}

publish_schema! {
    emit {
        binding([type RustSyncDispatch] "");
        section();
        item(FetchRequest);
        item(RustBody);
        item(RustResponse);
        item(RustCallback);
        item(LogLevel);
        item(RustHost);
        item(RustHostOptions);
        item(Binding);
    }
}
