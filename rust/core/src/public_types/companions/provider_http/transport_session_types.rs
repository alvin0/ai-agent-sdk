use super::super::super::*;
use super::super::provider_http::transport_connection::HttpTransportConnection;

external! { data ModelFailure => TypeModelFailure }
external! { host ModelInvocationContext => TypeModelInvocationContext }
external! { data ProviderRequestId => TypeProviderRequestId }
external! { data ResolvedTransportLimits => TypeResolvedTransportLimits }
external! { host Response => TypeResponse }
external! { data UsageCounters => TypeUsageCounters }

record! {
    #[doc = "One serialized request body, measured before anything is sent."]
    exported named data PreparedWireBody {
        #[doc = "The value handed to the diagnostic observer; never re-serialized."]
        readonly value: Unknown => "value";
        #[doc = "Exact bytes sent on the wire."]
        readonly encoded: String => "encoded";
        #[doc = "UTF-8 length of {@link encoded}."]
        readonly bytes: f64 => "bytes";
    }
}

union! {
    #[doc = "How the transport obtains the body."]
    #[doc = ""]
    #[doc = "A thunk exists because the pipeline that owns serialization also owns caching it"]
    #[doc = "across repeated `stream()` calls on one prepared call, and because building the"]
    #[doc = "body may itself do work that must observe the fused signal — which does not exist"]
    #[doc = "until the transport creates it."]
    exported named host WireBodySource {
        PreparedWireBody(PreparedWireBody),
        Variant(Paren<JsFn<(Arg<symbols::Signal, AbortSignal>,), Either<PreparedWireBody, Promise<PreparedWireBody>>>>),
    }
}

literals! {
    internal inline WireRequestRecordType {
        ProviderRequest => "provider-request",
    }
}

literals! {
    internal inline WireRequestRecordMethod {
        Post => "POST",
    }
}

record! {
    #[doc = "One exact wire request, observed immediately before dispatch."]
    #[doc = ""]
    #[doc = "Structurally identical to the generation pipeline's record, and deliberately"]
    #[doc = "declared here so the transport does not depend on a pipeline for its own shape."]
    exported named data WireRequestRecord {
        readonly schema_version: Int<1> => "schemaVersion";
        readonly r#type: WireRequestRecordType => "type";
        readonly id: String => "id";
        readonly timestamp: String => "timestamp";
        readonly provider: String => "provider";
        readonly model: String => "model";
        readonly method: WireRequestRecordMethod => "method";
        readonly url: String => "url";
        #[doc = "Credentials and cookies already replaced by `[REDACTED]`."]
        readonly headers: Readonly<Record<String, String>> => "headers";
        #[doc = "The exact serialized value. This may contain prompts and tool output."]
        readonly body: Unknown => "body";
        readonly body_bytes: f64 => "bodyBytes";
    }
}

record! {
    #[doc = "Everything the shared chain needs to issue ONE request."]
    exported named host HttpTransportRequestInput {
        #[doc = "The snapshot this request is bound to; read once, never re-read mid-request."]
        readonly connection: HttpTransportConnection => "connection";
        #[doc = "Provider display name used in every message this chain raises."]
        readonly display_name: String => "displayName";
        #[doc = "Route being served."]
        readonly provider: String => "provider";
        #[doc = "Wire model id."]
        readonly model: String => "model";
        #[doc = "Path appended to {@link HttpTransportConnection.baseUrl}."]
        readonly path: String => "path";
        #[doc = "Media type this pipeline requires back."]
        #[doc = ""]
        #[doc = "The transport does not enforce it — the `accept` header travels on the"]
        #[doc = "connection snapshot and the check belongs to whoever decodes — but it is carried"]
        #[doc = "on the session so `decode` states its expectation in one place."]
        readonly accept: String => "accept";
        readonly body: WireBodySource => "body";
        #[doc = "The caller's cancellation, fused with the deadline and our teardown."]
        readonly signal: AbortSignal => "signal", "Option::is_none";
        readonly context: ModelInvocationContext => "context", "Option::is_none";
        #[doc = "Override status-to-code mapping for a provider with codes of its own."]
        readonly error_code:
            JsFn<(Arg<symbols::Status, f64>, Arg<symbols::Detail, String>), String> => "errorCode", "Option::is_none";
        #[doc = "Best-effort diagnostic observer; never a dispatch veto."]
        readonly observe_request:
            JsFn<
                (Arg<symbols::Record, WireRequestRecord>,),
                Either<Promise<Void>, Void>,
            > => "observeRequest", "Option::is_none";
    }
}

literals! {
    #[doc = "Outcome vocabulary a pipeline may report for the attempt ledger."]
    exported named TransportAttemptStatus {
        Success => "success",
        Error => "error",
        Aborted => "aborted",
        Unknown => "unknown",
    }
}

record! {
    #[doc = "A response that already cleared every transport guard, plus its ledger hooks."]
    exported named host HttpTransportSession {
        #[doc = "The response; its body is still unread and is owned by the transport."]
        readonly response: Response => "response";
        readonly url: String => "url";
        readonly origin: String => "origin";
        #[doc = "Fused signal: caller + request deadline + transport teardown."]
        readonly signal: AbortSignal => "signal";
        #[doc = "Provider correlation id, when the response carried one."]
        readonly provider_request_id: ProviderRequestId => "providerRequestId", "Option::is_none";
        #[doc = "The id this request's own diagnostic record carries, whether or not"]
        #[doc = "`observeRequest` was configured to receive one. A response-side observer"]
        #[doc = "reuses it so the two halves of one call — sent and received — correlate"]
        #[doc = "without either side having to compute a fingerprint of its own."]
        readonly request_log_id: String => "requestLogId";
        #[doc = "Media type the pipeline asked for; see {@link HttpTransportRequestInput.accept}."]
        readonly accept: String => "accept";
        readonly limits: ResolvedTransportLimits => "limits";
        #[doc = "Record a usage report as attempt evidence."]
        #[doc = ""]
        #[doc = "Evidence only: whether a report is complete enough to leave the SDK as"]
        #[doc = "`TokenUsage` is a pipeline decision, and this hook does not make it."]
        readonly attempt_id: String => "attemptId", "Option::is_none";
        method report_usage:
            JsFn<(Arg<symbols::Usage, UsageCounters>, OptArg<symbols::Final, bool>), Void> => "reportUsage";
        #[doc = "Record the terminal outcome the decoded stream reported."]
        method report_outcome:
            JsFn<
                (
                    Arg<symbols::Status, TransportAttemptStatus>,
                    OptArg<symbols::Failure, ModelFailure>,
                ),
                Void,
            > => "reportOutcome";
    }
}

publish! {
    emit_0
    imports [
        type_only [
            [ModelFailure],
            [ModelInvocationContext],
            [ProviderRequestId],
            [UsageCounters],
        ] from "@alvin0/ai-agent-sdk-core";
        type_only [[HttpTransportConnection]] from "./connection.ts";
        mixed [[type ResolvedTransportLimits]] from "./limits.ts";
    ]
    items [
        PreparedWireBody,
        WireBodySource,
        WireRequestRecord,
        HttpTransportRequestInput,
        TransportAttemptStatus,
        HttpTransportSession,
    ]
}

pub mod symbols {
    symbols! {
        Detail => "detail",
        Failure => "failure",
        Final => "final",
        Record => "record",
        Signal => "signal",
        Status => "status",
        TypeModelFailure => "ModelFailure",
        TypeModelInvocationContext => "ModelInvocationContext",
        TypeProviderRequestId => "ProviderRequestId",
        TypeResolvedTransportLimits => "ResolvedTransportLimits",
        TypeResponse => "Response",
        TypeUsageCounters => "UsageCounters",
        Usage => "usage",
    }
}
