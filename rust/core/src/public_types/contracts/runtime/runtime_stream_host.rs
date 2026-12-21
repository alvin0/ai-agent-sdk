//! Core contract schema for `runtime/runtime-stream-host.ts`.

use crate::public_types::contracts::internal::rust_host::host::RustCallback;
use crate::public_types::contracts::stream::chunk::StreamChunk;
use crate::public_types::*;

literals! {
    internal inline PlanRetryKindValue {
        Retry => "retry",
    }
}

record! {
    internal inline data PlanRetryShape {
        readonly kind: PlanRetryKindValue => "kind";
        readonly always: bool => "always";
        readonly has_signal: bool => "hasSignal";
        readonly cap: f64 => "cap";
        readonly max_retries: f64 => "maxRetries";
        readonly retryable_codes: ReadonlyArray<String> => "retryableCodes";
        readonly initial_delay_ms: f64 => "initialDelayMs";
        readonly max_delay_ms: f64 => "maxDelayMs";
        readonly jitter_ratio: f64 => "jitterRatio";
    }
}

literals! {
    internal inline PlanFailoverKindValue {
        Failover => "failover",
    }
}

record! {
    internal inline data PlanFailoverShape {
        readonly kind: PlanFailoverKindValue => "kind";
        readonly order: ReadonlyArray<f64> => "order";
    }
}

union! {
    internal named data Plan {
        Retry(Box<PlanRetryShape>),
        Failover(Box<PlanFailoverShape>),
    }
}

union! {
    internal named data Member {
        Number(f64),
        Undefined(Undefined),
    }
}

union! {
    internal inline data StreamHostTeardownTimeoutMsUnion {
        Number(f64),
        Undefined(Undefined),
    }
}

record! {
    internal named host StreamHost {
        readonly teardown_timeout_ms: StreamHostTeardownTimeoutMsUnion => "teardownTimeoutMs", "Option::is_none";
        method open: JsFn<(Arg<symbols::Member, Member>,), AsyncIterable<StreamChunk>> => "open";
        readonly effects: Readonly<Record<String, RustCallback>> => "effects";
        method transform: JsFn<(Arg<symbols::Chunk, StreamChunk>, Arg<symbols::Member, Member>,),
            StreamChunk> => "transform", "Option::is_none";
    }
}

publish_schema! {
    emit {
        link(type_only [[GenerateOptions]] from "../contract/generate-options.ts");
        section();
        binding([type RustCallback] "");
        section();
        link(type_only [[StreamChunk]] from "../stream/chunk.ts");
        item(Plan);
        item(Member);
        item(StreamHost);
    }
}
