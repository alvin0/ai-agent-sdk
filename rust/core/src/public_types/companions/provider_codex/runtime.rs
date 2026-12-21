use super::super::super::*;

external! { host Response => TypeResponse }

alias! {
    internal Effect = JsFn<(Arg<symbols::Input, Any>,), Unknown>;
}

alias! {
    exported Callback = JsFn<(Arg<symbols::Input, Unknown>, Arg<symbols::Signal, AbortSignal>), Unknown>;
}

record! {
    exported named data Fault {
        mutable r#type: String => "type";
        mutable message: String => "message";
        mutable code: String => "code";
        mutable status: Either<f64, Null> => "status", "Option::is_none";
        mutable cause: Unknown => "cause", "Option::is_none";
    }
}

alias! {
    internal Rehydrate = JsFn<(Arg<symbols::Error, Fault>,), Unknown>;
}

record! {
    internal named host Host {
        mutable fetch: ValueQuery<symbols::ValueFetch> => "fetch", "Option::is_none";
        mutable error_details: JsFn<(Arg<symbols::Error, Unknown>,), Obj> => "errorDetails", "Option::is_none";
        mutable preserve_response: bool => "preserveResponse", "Option::is_none";
        mutable on_cancel_body:
            JsFn<(Arg<symbols::Settlement, Promise<Void>>,), Void> => "onCancelBody", "Option::is_none";
        mutable take_body: JsFn<(Arg<symbols::Response, Response>,), bool> => "takeBody", "Option::is_none";
        mutable callbacks: ReadonlyMap<String, Callback> => "callbacks", "Option::is_none";
    }
}

record! {
    internal named host Runtime {
        method glue:
            JsFn<
                (Arg<symbols::Method, String>, Arg<symbols::Args, Vec<Unknown>>, Arg<symbols::Hooks, Obj>),
                Unknown,
            > => "glue";
        method endpoint_policy:
            JsFn<
                (
                    Arg<symbols::Operation, String>,
                    Arg<symbols::Input, Unknown>,
                    Arg<symbols::Effects, Record<String, Effect>>,
                    Arg<symbols::Rehydrate, Rehydrate>,
                ),
                Unknown,
            > => "endpointPolicy";
        method endpoint_task:
            JsFn<
                (
                    Arg<symbols::Input, Unknown>,
                    Arg<symbols::Host, Host>,
                    OptArg<symbols::Signal, AbortSignal>,
                    OptArg<symbols::Rehydrate, Rehydrate>,
                ),
                Promise<Unknown>,
            > => "endpointTask";
    }
}

publish! {
    emit_0
    imports []
    items [
        Effect,
        Callback,
        Fault,
        Rehydrate,
        Host,
        Runtime,
    ]
}

pub mod symbols {
    symbols! {
        Args => "args",
        Effects => "effects",
        Error => "error",
        Hooks => "hooks",
        Host => "host",
        Input => "input",
        Method => "method",
        Operation => "operation",
        Rehydrate => "rehydrate",
        Response => "response",
        Settlement => "settlement",
        Signal => "signal",
        TypeResponse => "Response",
        ValueFetch => "fetch",
    }
}
