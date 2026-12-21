use super::super::super::*;

external! { host Error => TypeError }

alias! {
    exported Callback = JsFn<(Arg<symbols::Payload, Unknown>, Arg<symbols::Signal, AbortSignal>), Unknown>;
}

record! {
    exported named host JournalState {
        method policy:
            GenericFn<
                symbols::T,
                Unconstrained,
                (Arg<symbols::Operation, String>, Arg<symbols::Input, Unknown>),
                Parameter<symbols::T>,
            > => "policy";
        method task:
            JsFn<
                (
                    Arg<symbols::Operation, String>,
                    Arg<symbols::Input, Unknown>,
                    OptArg<symbols::Signal, AbortSignal>,
                    OptArg<symbols::ScopedCallbacks, ReadonlyMap<String, Callback>>,
                ),
                Promise<Unknown>,
            > => "task";
    }
}

record! {
    internal named host Runtime {
        method glue:
            JsFn<
                (Arg<symbols::Method, String>, Arg<symbols::Args, Vec<Unknown>>, Arg<symbols::Hooks, Obj>),
                Unknown,
            > => "glue";
        method call_host: JsFn<(Arg<symbols::Name, String>, Arg<symbols::Payload, String>), Unknown> => "callHost";
        method journal:
            JsFn<
                (
                    Arg<symbols::Options, Unknown>,
                    Arg<symbols::Callbacks, ReadonlyMap<String, Callback>>,
                    Arg<
                        symbols::RehydrateError,
                        JsFn<
                            (
                                Arg<symbols::Error, Unknown>,
                                Arg<
                                    symbols::ResolveHandle,
                                    JsFn<(Arg<symbols::Value, Unknown>,), Unknown>,
                                >,
                            ),
                            Unknown,
                        >,
                    >,
                ),
                JournalState,
            > => "journal";
        method task:
            JsFn<
                (
                    Arg<symbols::Operation, String>,
                    Arg<symbols::Input, Unknown>,
                    Arg<symbols::Callbacks, ReadonlyMap<String, Callback>>,
                    OptArg<symbols::Signal, AbortSignal>,
                    OptArg<
                        symbols::RehydrateError,
                        JsFn<
                            (
                                Arg<symbols::Error, Unknown>,
                                Arg<symbols::ResolveHandle, JsFn<(Arg<symbols::Value, Unknown>,), Unknown>>,
                            ),
                            Unknown,
                        >,
                    >,
                ),
                Promise<Unknown>,
            > => "task";
        method borrow:
            GenericFn<
                symbols::T,
                Unconstrained,
                (Arg<symbols::Name, String>, Arg<symbols::Callback, JsFn<(), Parameter<symbols::T>>>),
                Parameter<symbols::T>,
            > => "borrow";
        method policy:
            GenericFn<
                symbols::T,
                Unconstrained,
                (
                    Arg<symbols::Operation, String>,
                    Arg<symbols::Input, Unknown>,
                    OptArg<
                        symbols::Dispatch,
                        JsFn<(Arg<symbols::Kind, String>, Arg<symbols::Payload, Unknown>), Unknown>,
                    >,
                    OptArg<
                        symbols::Rehydrate,
                        JsFn<
                            (Arg<symbols::Type, String>, Arg<symbols::Message, String>),
                            Either<Error, Undefined>,
                        >,
                    >,
                ),
                Parameter<symbols::T>,
            > => "policy";
        method effect:
            JsFn<
                (
                    Arg<symbols::Operation, String>,
                    Arg<symbols::Callback, Callback>,
                    OptArg<symbols::Signal, AbortSignal>,
                ),
                Promise<Unknown>,
            > => "effect";
    }
}

publish! {
    emit_0
    imports []
    items [
        Callback,
        JournalState,
        Runtime,
    ]
}

pub mod symbols {
    symbols! {
        Args => "args",
        Callback => "callback",
        Callbacks => "callbacks",
        Dispatch => "dispatch",
        Error => "error",
        Hooks => "hooks",
        Input => "input",
        Kind => "kind",
        Message => "message",
        Method => "method",
        Name => "name",
        Operation => "operation",
        Options => "options",
        Payload => "payload",
        Rehydrate => "rehydrate",
        RehydrateError => "rehydrateError",
        ResolveHandle => "resolveHandle",
        ScopedCallbacks => "scopedCallbacks",
        Signal => "signal",
        T => "T",
        Type => "type",
        TypeError => "Error",
        Value => "value",
    }
}
