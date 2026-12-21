use super::super::super::*;

external! { host URL => TypeUrl }

record! {
    exported named host FetchObservationExporterOptions {
        readonly id: String => "id", "Option::is_none";
        readonly endpoint: Either<String, URL> => "endpoint";
        readonly headers: Readonly<Record<String, String>> => "headers", "Option::is_none";
        readonly fetch: ValueQuery<symbols::ValueFetch> => "fetch", "Option::is_none";
        #[doc = "Permit cleartext only for localhost/loopback test endpoints."]
        readonly allow_insecure_http: bool => "allowInsecureHttp", "Option::is_none";
        readonly request_timeout_ms: f64 => "requestTimeoutMs", "Option::is_none";
        readonly max_attempts: f64 => "maxAttempts", "Option::is_none";
        readonly base_delay_ms: f64 => "baseDelayMs", "Option::is_none";
        readonly max_delay_ms: f64 => "maxDelayMs", "Option::is_none";
        readonly max_batch_events: f64 => "maxBatchEvents", "Option::is_none";
        readonly max_batch_bytes: f64 => "maxBatchBytes", "Option::is_none";
        readonly max_ack_bytes: f64 => "maxAckBytes", "Option::is_none";
        readonly max_ack_chunks: f64 => "maxAckChunks", "Option::is_none";
        #[doc = "Deterministic injection for tests; defaults to `Math.random`."]
        readonly random: JsFn<(), f64> => "random", "Option::is_none";
        #[doc = "Timer injection for tests; defaults to an abortable Web timer."]
        readonly delay:
            JsFn<
                (Arg<symbols::Milliseconds, f64>, Arg<symbols::Signal, AbortSignal>),
                Promise<Void>,
            > => "delay", "Option::is_none";
        #[doc = "Clock injection used only for HTTP-date `Retry-After`."]
        readonly now: JsFn<(), f64> => "now", "Option::is_none";
    }
}

record! {
    exported named host ResolvedOptions {
        readonly endpoint: URL => "endpoint";
        readonly headers: Readonly<Record<String, String>> => "headers";
        readonly fetch: ValueQuery<symbols::ValueFetch> => "fetch";
        readonly request_timeout_ms: f64 => "requestTimeoutMs";
        readonly max_attempts: f64 => "maxAttempts";
        readonly base_delay_ms: f64 => "baseDelayMs";
        readonly max_delay_ms: f64 => "maxDelayMs";
        readonly max_batch_events: f64 => "maxBatchEvents";
        readonly max_batch_bytes: f64 => "maxBatchBytes";
        readonly max_ack_bytes: f64 => "maxAckBytes";
        readonly max_ack_chunks: f64 => "maxAckChunks";
        readonly random: JsFn<(), f64> => "random";
        readonly delay:
            JsFn<(Arg<symbols::Milliseconds, f64>, Arg<symbols::Signal, AbortSignal>), Promise<Void>> => "delay";
        readonly now: JsFn<(), f64> => "now";
    }
}

publish! {
    emit_0
    imports []
    items [
        FetchObservationExporterOptions,
        ResolvedOptions,
    ]
}

pub mod symbols {
    symbols! {
        Milliseconds => "milliseconds",
        Signal => "signal",
        TypeUrl => "URL",
        ValueFetch => "fetch",
    }
}
