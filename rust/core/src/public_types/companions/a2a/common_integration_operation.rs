use super::super::super::*;

external! { host SdkLogger => TypeSdkLogger }

literals! {
    internal inline A2AIntegrationFamilyValue {
        ClientLink => "a2a-client-link",
        Server => "a2a-server",
    }
}

alias! {
    exported A2AIntegrationFamily = A2AIntegrationFamilyValue
        as KeyOf<ValueQuery<symbols::ValueA2AIntegrationOperations>>;
}

literals! {
    internal inline A2AIntegrationOperationNameValue {
        AgentCardResolve => "agent-card-resolve",
        Link => "link",
        Send => "send",
        Stream => "stream",
        Unlink => "unlink",
        Request => "request",
        Execute => "execute",
        Cancel => "cancel",
        Dispose => "dispose",
    }
}

alias! {
    exported A2AIntegrationOperationName = A2AIntegrationOperationNameValue as
        Index<Index<Paren<ValueQuery<symbols::ValueA2AIntegrationOperations>>, A2AIntegrationFamily>, f64>;
}

record! {
    exported named host A2AIntegrationAttempt {
        method success: JsFn<(), Void> => "success";
        method fail: JsFn<(OptArg<symbols::ErrorCode, String>,), Void> => "fail";
        method abort: JsFn<(), Void> => "abort";
    }
}

record! {
    exported named host A2AIntegrationOperation
        extends [A2AIntegrationAttempt]
        flatten [base: A2AIntegrationAttempt] {
        method attempt: JsFn<(Arg<symbols::AttemptNumber, f64>,), A2AIntegrationAttempt> => "attempt";
    }
}

literals! {
    internal inline HostBeginProfile {
        A2a => "a2a",
    }
}

literals! {
    internal inline HostErrorCodeProfile {
        A2a => "a2a",
    }
}

record! {
    internal named host Host {
        method begin:
            JsFn<
                (
                    Arg<symbols::Profile, HostBeginProfile>,
                    Arg<symbols::Logger, Either<SdkLogger, Undefined>>,
                    Arg<symbols::Family, A2AIntegrationFamily>,
                    Arg<symbols::Operation, A2AIntegrationOperationName>,
                ),
                A2AIntegrationOperation,
            > => "begin";
        method error_code:
            JsFn<(Arg<symbols::Profile, HostErrorCodeProfile>, Arg<symbols::Error, Unknown>), String> => "errorCode";
        method child:
            JsFn<
                (Arg<symbols::Logger, Either<SdkLogger, Undefined>>, Arg<symbols::Scope, String>),
                Either<SdkLogger, Undefined>,
            > => "child";
    }
}

publish! {
    emit_0
    imports []
    items [
        A2AIntegrationFamily,
        A2AIntegrationOperationName,
        A2AIntegrationAttempt,
        A2AIntegrationOperation,
        Host,
    ]
}

pub mod symbols {
    symbols! {
        AttemptNumber => "attemptNumber",
        Error => "error",
        ErrorCode => "errorCode",
        Family => "family",
        Logger => "logger",
        Operation => "operation",
        Profile => "profile",
        Scope => "scope",
        TypeSdkLogger => "SdkLogger",
        ValueA2AIntegrationOperations => "A2A_INTEGRATION_OPERATIONS",
    }
}
