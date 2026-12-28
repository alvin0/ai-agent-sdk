//! Typed request and reply channels for effect receivers. Carry the identity
//! through both sides. Payloads from structured reads use the actual projection
//! type so a schema change cannot leave a stale independent declaration.
use super::{Fields, Module, leases::record, quote};

struct Channel {
    request: &'static str,
    reply: &'static str,
    identity: Fields,
    input: Fields,
    output: Fields,
}
fn branch(tag: &str, name: &str, identity: Fields, fields: Fields) -> String {
    let mut values = vec![format!("{tag}: {}", quote(name))];
    for (name, ty) in identity.iter().chain(fields) {
        values.push(format!("{name}: {ty}"));
    }
    format!("{{ {} }}", values.join("; "))
}

fn channel(m: &mut Module, request: &str, tag: &str, reply: &str, rows: &[Channel], errors: &[(&str, Fields)]) {
    m.line(&format!("export type {request} ="));
    for row in rows {
        m.line(&format!("  | {}", branch(tag, row.request, row.identity, row.input)));
    }
    m.line(&format!("export type {reply} ="));
    for row in rows {
        m.line(&format!("  | {}", branch("kind", row.reply, row.identity, row.output)));
    }
    for &(fault, fields) in errors {
        m.line(&format!("  | {}", branch("kind", fault, &[], fields)));
    }
}

pub(super) fn emit(m: &mut Module) {
    m.import("import type", &["AgentMemorySnapshot"], "../../agent/memory/memory.ts");
    m.import(
        "import type",
        &["CapturedMemoryBinding"],
        "../../agent/memory/persistence-types.ts",
    );
    m.import(
        "import type",
        &[
            "DeliveryMode",
            "ObservationResource",
            "ObservationEvent",
            "SafeErrorRecord",
            "CorrelationContext",
            "OpenObservationSpanInput",
            "OperationStatus",
            "ModelCallReport",
        ],
        "../../observation/index.ts",
    );
    m.import("import type", &["HookEventName"], "../../agent/hooks/types.ts");
    let id: Fields = &[("id", "number")];
    record(
        m,
        "MemoryStoreDescriptor",
        &[
            ("bindingId", "string"),
            ("requirement", "CapturedMemoryBinding['requirement']"),
            (
                "scope",
                "{ kind: 'fixed'; key: string } | { kind: 'conversation'; namespace: string }",
            ),
            ("timeoutMs?", "number | undefined"),
        ],
    );
    record(
        m,
        "StoreFailure",
        &[
            ("status", "'failed'"),
            (
                "facts",
                "{ callerAborted: boolean; operationAborted: boolean; dispatched: boolean }",
            ),
        ],
    );
    channel(
        m,
        "MemoryStoreRequest",
        "action",
        "MemoryStoreCompletion",
        &[
            Channel {
                request: "load",
                reply: "memoryStoreLoaded",
                identity: id,
                input: &[("key", "string"), ("maxItems", "number"), ("timeoutMs?", "number")],
                output: &[(
                    "result",
                    "{ status: 'loaded'; revision: string; snapshot: AgentMemorySnapshot } | { status: 'not-found' } | StoreFailure",
                )],
            },
            Channel {
                request: "commit",
                reply: "memoryStoreSaved",
                identity: id,
                input: &[
                    ("key", "string"),
                    (
                        "input",
                        "{ snapshot: AgentMemorySnapshot; expectedRevision: string | null }",
                    ),
                    ("timeoutMs?", "number"),
                ],
                output: &[("result", "{ status: 'committed'; revision: string } | StoreFailure")],
            },
        ],
        &[],
    );
    record(
        m,
        "ObservationStart",
        &[
            (
                "observer",
                "{ mode: DeliveryMode; resource: ObservationResource; failure?: SafeErrorRecord }",
            ),
            ("agentId", "string"),
            ("conversationId", "string"),
        ],
    );
    record(m, "SequenceReceipt", &[("id", "number"), ("nextSequence", "number")]);
    record(
        m,
        "ProviderScope",
        &[
            ("correlation", "CorrelationContext"),
            ("lease", "SequenceReceipt"),
            ("monotonicOrigin", "number"),
        ],
    );
    let span: Fields = &[("handle", "number")];
    channel(
        m,
        "ObservationAction",
        "kind",
        "ObservationReply",
        &[
            Channel {
                request: "open",
                reply: "open",
                identity: span,
                input: &[("input", "OpenObservationSpanInput")],
                output: &[("correlation", "CorrelationContext"), ("traceparent", "string")],
            },
            Channel {
                request: "end",
                reply: "end",
                identity: span,
                input: &[
                    ("status", "OperationStatus"),
                    ("endedAt", "string"),
                    ("monotonicMs", "number"),
                ],
                output: &[],
            },
            Channel {
                request: "capture",
                reply: "capture",
                identity: &[],
                input: &[
                    ("event", "ObservationEvent | { ticket: true; eventId: string }"),
                    ("checkpoint", "boolean"),
                ],
                output: &[
                    ("eventId", "string"),
                    (
                        "receipt",
                        "{ eventId: string | null; status: string | null; durable: boolean | null; boundary: string | null; reason: string | null | undefined } | null",
                    ),
                ],
            },
        ],
        &[
            ("span-failed", &[("handle", "number"), ("error", "SafeErrorRecord")]),
            ("capture-failed", &[("eventId", "string"), ("error", "SafeErrorRecord")]),
        ],
    );
    record(
        m,
        "UsageEstimation",
        &[("report", "ModelCallReport"), ("milliseconds", "number")],
    );
    record(
        m,
        "UsageReceipt",
        &[
            ("modelCallId", "string"),
            (
                "estimate",
                "{ kind: 'counters'; counters: Partial<Record<'inputTokens' | 'outputTokens' | 'totalTokens' | 'cacheReadTokens' | 'cacheWriteTokens' | 'reasoningTokens', number>> } | { kind: 'failed' } | { kind: 'cancelled'; message: string; code?: string }",
            ),
        ],
    );
    record(
        m,
        "Handler",
        &[
            ("id", "number"),
            ("timeoutMs", "number"),
            ("background", "boolean"),
            ("matchRegex", "boolean"),
            ("fields", "readonly string[]"),
        ],
    );
    record(
        m,
        "Wave",
        &[
            ("event", "HookEventName"),
            ("subject?", "string"),
            ("handlers", "readonly Handler[]"),
        ],
    );
    record(
        m,
        "Receipt",
        &[
            ("id", "number"),
            (
                "result",
                "{ kind: 'returned'; output: Record<string, unknown> } | { kind: 'observed'; returned: boolean; threw: boolean; aborted: boolean; timedOut: boolean; label: string | undefined; output: Record<string, unknown> | undefined }",
            ),
        ],
    );
    record(
        m,
        "Accepted",
        &[
            ("unmatched", "number[]"),
            ("receipts", "Receipt[]"),
            ("background", "number[]"),
            ("copyFailed?", "true"),
        ],
    );
}
