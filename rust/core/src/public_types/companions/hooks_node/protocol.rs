use super::super::super::*;

external! { host Response => TypeResponse }

record! {
    exported named data HookDiagnostic {
        readonly message: String => "message";
        readonly event: String => "event", "Option::is_none";
        readonly file: String => "file", "Option::is_none";
        readonly key: String => "key", "Option::is_none";
    }
}

record! {
    exported named host HookTransportOptions {
        readonly project_dir: String => "projectDir", "Option::is_none";
        readonly timeout_ms: f64 => "timeoutMs", "Option::is_none";
        readonly on_diagnostic:
            JsFn<(Arg<symbols::Diagnostic, HookDiagnostic>,), Void> => "onDiagnostic", "Option::is_none";
    }
}

alias! {
    internal JsonObject = Record<String, Unknown>;
}

publish! {
    emit_0
    imports []
    items [
        HookDiagnostic,
        HookTransportOptions,
        JsonObject,
    ]
}

record! {
    internal inline host BridgeRunOptions {
        mutable fetch: ValueQuery<symbols::ValueFetch> => "fetch", "Option::is_none";
        mutable preserve_response: bool => "preserveResponse", "Option::is_none";
        mutable take_body: JsFn<(Arg<symbols::Response, Response>,), bool> => "takeBody", "Option::is_none";
        mutable rehydrate_error:
            JsFn<
                (
                    Arg<symbols::Error, Unknown>,
                    Arg<
                        symbols::Cause,
                        JsFn<(Arg<symbols::Value, Unknown>,), Unknown>,
                    >,
                ),
                Unknown,
            > => "rehydrateError", "Option::is_none";
    }
}

record! {
    exported named host Bridge {
        method run:
            GenericFn<
                symbols::T,
                Unconstrained,
                (
                    Arg<symbols::Operation, String>,
                    Arg<symbols::Input, Unknown>,
                    Arg<symbols::Options, BridgeRunOptions>,
                    OptArg<symbols::Signal, AbortSignal>,
                ),
                Promise<Parameter<symbols::T>>,
            > => "run";
        method policy:
            GenericFn<
                symbols::T,
                Unconstrained,
                (
                    Arg<symbols::Operation, String>,
                    Arg<symbols::Input, Unknown>,
                    OptArg<
                        symbols::Effect,
                        JsFn<(Arg<symbols::Kind, String>, Arg<symbols::Input, Any>), Unknown>,
                    >,
                ),
                Parameter<symbols::T>,
            > => "policy";
    }
}

publish! {
    emit_1
    imports []
    items [
        Bridge,
    ]
}

pub mod symbols {
    symbols! {
        Cause => "cause",
        Diagnostic => "diagnostic",
        Effect => "effect",
        Error => "error",
        Input => "input",
        Kind => "kind",
        Operation => "operation",
        Options => "options",
        Response => "response",
        Signal => "signal",
        T => "T",
        TypeResponse => "Response",
        Value => "value",
        ValueFetch => "fetch",
    }
}
