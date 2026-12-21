use super::super::super::*;

record! {
    exported named host RustTask {
        method poll: JsFn<(), String> => "poll";
        method complete_json: JsFn<(Arg<symbols::Id, f64>, Arg<symbols::Json, String>), Void> => "completeJson";
        method fail: JsFn<(Arg<symbols::Id, f64>, Arg<symbols::Json, String>), Void> => "fail";
        method abort: JsFn<(Arg<symbols::Json, String>,), Void> => "abort";
        method free: JsFn<(), Void> => "free";
    }
}

record! {
    exported named host A2AStream {
        method event: JsFn<(Arg<symbols::Bytes, f64>,), f64> => "event";
        method reduce: JsFn<(Arg<symbols::Event, String>,), Void> => "reduce";
        method finish: JsFn<(), String> => "finish";
        method free: JsFn<(), Void> => "free", "Option::is_none";
    }
}

record! {
    internal inline host A2ARustRuntimeA2ASseResult {
        method push: JsFn<(Arg<symbols::Chunk, String>, Arg<symbols::Eof, bool>), String> => "push";
        method free: JsFn<(), Void> => "free", "Option::is_none";
    }
}

record! {
    internal named host A2ARustRuntime {
        method a2a_link_js:
            JsFn<
                (
                    Arg<symbols::Method, String>,
                    Arg<symbols::Args, Vec<Unknown>>,
                    Arg<symbols::Hooks, Obj>,
                ),
                Unknown,
            > => "a2aLinkJs";
        method a2a_executor_js:
            JsFn<
                (
                    Arg<symbols::Method, String>,
                    Arg<symbols::Args, Vec<Unknown>>,
                    Arg<symbols::Hooks, Obj>,
                ),
                Unknown,
            > => "a2aExecutorJs";
        readonly a2_a_sse: JsConstructor<(), A2ARustRuntimeA2ASseResult> => "A2ASse";
        readonly a2_a_stream:
            JsConstructor<(Arg<symbols::MaxEvents, f64>, Arg<symbols::MaxBytes, f64>), A2AStream> => "A2AStream";
        method call_host: JsFn<(Arg<symbols::Callback, String>, Arg<symbols::Payload, String>), RustTask> => "callHost";
        method a2a_execute: JsFn<(), RustTask> => "a2aExecute";
        method a2a_call: JsFn<(Arg<symbols::Operation, String>, Arg<symbols::Args, String>), String> => "a2aCall";
    }
}

literals! {
    internal named Backend {
        Native => "native",
        Wasm => "wasm",
    }
}

publish! {
    emit_0
    imports []
    items [
        RustTask,
        A2AStream,
        A2ARustRuntime,
        Backend,
    ]
}

pub mod symbols {
    symbols! {
        Args => "args",
        Bytes => "bytes",
        Callback => "callback",
        Chunk => "chunk",
        Eof => "eof",
        Event => "event",
        Hooks => "hooks",
        Id => "id",
        Json => "json",
        MaxBytes => "maxBytes",
        MaxEvents => "maxEvents",
        Method => "method",
        Operation => "operation",
        Payload => "payload",
    }
}
