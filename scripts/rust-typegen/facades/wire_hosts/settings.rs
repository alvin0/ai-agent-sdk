use super::{
    Module,
    constants_shape::{
        Value::{Number, Record, Text},
        emit,
    },
};

pub(super) fn journal(m: &mut Module) {
    const MIB: u64 = 1024 * 1024;
    emit(
        m,
        true,
        "JOURNAL_LIMITS",
        None,
        Record(vec![
            ("recoverySegmentBytes", Number(65 * MIB)),
            ("cursorBytes", Number(64 * MIB)),
            ("identifierCharacters", Number(64)),
        ])
        .freeze(),
    );
    emit(
        m,
        true,
        "JOURNAL_FILES",
        None,
        Record(vec![
            ("runtimeDirectory", Text("runtime-delivery")),
            ("runtimeCursor", Text("cursor.json")),
        ])
        .freeze(),
    );
}
pub(super) fn provider(m: &mut Module) {
    emit(
        m,
        true,
        "PROVIDER_CONFORMANCE_DEFAULTS",
        None,
        Record(vec![
            ("caseTimeoutMs", Number(5000)),
            ("startupTimeoutMs", Number(5000)),
            ("closeTimeoutMs", Number(5000)),
            ("prompt", Text("CONFORMANCE_PROMPT/PRIVATE~SENTINEL%")),
            (
                "failureSentinel",
                Text("CONFORMANCE_PRIVATE_FAILURE/DO_NOT_EXPORT~SENTINEL%2026-09-03"),
            ),
        ])
        .freeze(),
    );
}
pub(super) fn embedding(m: &mut Module) {
    m.import("import", &["requireRuntime"], "../../internal/rust-runtime.ts");
    m.line("/** The sentinel in each input makes trace privacy testable by substring. */");
    emit(
        m,
        true,
        "EMBEDDING_CONFORMANCE_DEFAULTS",
        None,
        Record(vec![
            ("inputCount", Number(4)),
            ("corpusCount", Number(12)),
            (
                "contentSentinel",
                Text("EMBEDDING_CONFORMANCE_CONTENT/PRIVATE~SENTINEL%"),
            ),
            ("cacheScope", Text("embedding-conformance/tenant-a")),
            ("alternateCacheScope", Text("embedding-conformance/tenant-b")),
            ("purpose", Text("retrieval-document")),
            ("alternatePurpose", Text("retrieval-query")),
        ])
        .narrow()
        .freeze(),
    );
    m.line("/** Deterministic inputs for one conformance case. */");
    m.line("export function embeddingConformanceInputs(count: number, label: string): readonly string[] {");
    m.line("  return requireRuntime().glue('embeddingConformanceInputs', [count, label], {}) as readonly string[]");
    m.line("}");
}
