use super::super::super::*;
use super::super::decision_adapter::types::DecisionResult;

external! { host ModelInvocationContext => TypeModelInvocationContext }
external! { host SdkLogger => TypeSdkLogger }
external! { data UsageCounters => TypeUsageCounters }

record! {
    exported named host DecisionHttpHost {
        readonly label: String => "label";
        readonly read_usage: JsFn<(Arg<symbols::Value, Unknown>,), Either<UsageCounters, Undefined>> => "readUsage";
        readonly base_url: String => "baseUrl";
        readonly credential:
            Either<
                String,
                Paren<
                    JsFn<
                        (Arg<symbols::Signal, AbortSignal>, Arg<symbols::Logger, SdkLogger>),
                        Promise<String>,
                    >,
                >,
            > => "credential";
        readonly fetch: ValueQuery<symbols::ValueGlobalThisFetch> => "fetch";
        readonly headers: Readonly<Record<String, String>> => "headers";
        readonly max_response: f64 => "maxResponse";
        readonly timeout: f64 => "timeout";
    }
}

record! {
    exported named host DecisionHttpRequest {
        readonly provider: String => "provider";
        readonly model: String => "model";
        readonly path: String => "path";
        readonly body: Either<String, Undefined> => "body";
        readonly caller_signal: AbortSignal => "callerSignal", "Option::is_none";
        readonly context: ModelInvocationContext => "context", "Option::is_none";
        readonly decode: JsFn<(Arg<symbols::Value, Unknown>,), WithoutTypeArguments<DecisionResult>>
            => "decode", "Option::is_none";
        readonly timeout: f64 => "timeout", "Option::is_none";
        readonly public_headers: Readonly<Record<String, String>> => "publicHeaders", "Option::is_none";
    }
}

publish! {
    emit_0
    imports []
    items [
        DecisionHttpHost,
        DecisionHttpRequest,
    ]
}

pub mod symbols {
    symbols! {
        Logger => "logger",
        Signal => "signal",
        TypeModelInvocationContext => "ModelInvocationContext",
        TypeSdkLogger => "SdkLogger",
        TypeUsageCounters => "UsageCounters",
        Value => "value",
        ValueGlobalThisFetch => "globalThis.fetch",
    }
}
