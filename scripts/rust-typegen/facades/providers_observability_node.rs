//! observability package facades: journal failures, frames, option capture, runtime batches and
//! segment recovery (`glue('nodeObservation')`), the OpenTelemetry bridge (`glue('otelLifecycle')`),
//! the Fetch exporter (`glue('fetchObservation')`), IndexedDB support (`glue('indexedDbSupport')`)
//! and the Node and browser lifecycles (`glue('observationLifecycle')`).

use super::super::{
    Binding::{Type, Value},
    Module, link,
};
use super::a2a::{Params, Surface, hooks, surfaces};
use super::codex_surface::verbatim;

fn glue(name: &'static str, params: Params, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("requireRuntime", "glue")
        .operation("nodeObservation")
}

const FAILURE_HOOKS: [&str; 3] = ["requireRuntime", "NODE_OBSERVATION_ERROR_CODES", "NodeObservationError"];
const RECOVERY_HOOKS: [&str; 12] = [
    "requireRuntime",
    "NODE_OBSERVATION_ERROR_CODES",
    "NodeObservationError",
    "deepFreeze",
    "JOURNAL_LIMITS",
    "join",
    "lstat",
    "chmod",
    "readFile",
    "truncate",
    "readdir",
    "rename",
];

fn runtime(module: &mut Module) {
    link(module, false, &[Value("requireRuntime")], "../internal/rust-runtime.ts");
}

fn failure(module: &mut Module) {
    link(
        module,
        false,
        &[Value("NODE_OBSERVATION_ERROR_CODES"), Value("NodeObservationError")],
        "../common/errors.ts",
    );
}

/// The filesystem and failure links of both recovery entry points.
fn recovery_links(module: &mut Module) {
    link(module, false, &[Value("deepFreeze")], "@alvin0/ai-agent-sdk-core");
    let fs = [
        Value("chmod"),
        Value("lstat"),
        Value("readFile"),
        Value("readdir"),
        Value("rename"),
        Value("truncate"),
    ];
    link(module, false, &fs, "node:fs/promises");
    link(module, false, &[Value("join")], "node:path");
    failure(module);
    runtime(module);
    link(module, false, &[Value("JOURNAL_LIMITS")], "./config.ts");
}

pub(super) fn errors(module: &mut Module) {
    failure(module);
    runtime(module);
    hooks(module, &FAILURE_HOOKS);
    let params = &[
        ("code", "'corrupt' | 'io'"),
        ("message", "string"),
        ("cause?", "unknown"),
    ];
    glue("journalFailure", params, "NodeObservationError", "journalFailure").emit(module);
}

pub(super) fn frame(module: &mut Module) {
    link(module, false, &[Type("ObservationEvent")], "@alvin0/ai-agent-sdk-core");
    runtime(module);
    hooks(module, &["requireRuntime"]);
    surfaces(
        module,
        vec![
            glue("journalChecksum", &[("payloadJson", "string")], "string", "checksum"),
            glue(
                "validObservationEvent",
                &[("event", "unknown"), ("eventId", "string")],
                "event is ObservationEvent",
                "validEvent",
            )
            .cast("boolean"),
            glue(
                "isoDate",
                &[("_effect", "string"), ("value", "unknown")],
                "boolean",
                "isoDate",
            ),
        ],
    );
}

pub(super) fn runtime_frame(module: &mut Module) {
    link(module, false, &[Type("ObservationEvent")], "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[Type("ObservationExportItem")],
        "@alvin0/ai-agent-sdk-core/observability",
    );
    failure(module);
    runtime(module);
    crate::companions::observability_node::journal_runtime_frame::emit_0(module);
    hooks(module, &FAILURE_HOOKS);
    let line = &[("line", "string"), ("segment", "string"), ("lineNumber", "number")];
    surfaces(
        module,
        vec![
            glue(
                "captureRuntimeJournalItem",
                &[("item", "ObservationExportItem")],
                "CapturedRuntimeItem",
                "captureItem",
            ),
            glue("parseRuntimeJournalLine", line, "RuntimeJournalRecord", "parseLine"),
        ],
    );
}

pub(super) fn runtime_options(module: &mut Module) {
    link(module, false, &[Value("randomBytes")], "node:crypto");
    link(
        module,
        false,
        &[Type("ObservationBoundary")],
        "@alvin0/ai-agent-sdk-core",
    );
    runtime(module);
    link(module, false, &[Type("JsonlObservationJournalOptions")], "./types.ts");
    crate::companions::observability_node::journal_runtime_options::emit_0(module);
    hooks(module, &["requireRuntime", "randomBytes"]);
    let options = &[("options", "JsonlObservationJournalOptions")];
    surfaces(
        module,
        vec![
            glue(
                "captureRuntimeJournalOptions",
                options,
                "RuntimeJournalOptions",
                "runtimeOptions",
            ),
            glue(
                "journalLimits",
                options,
                "LimitPlan & Pick<RuntimeJournalOptions, 'now' | 'segmentId'>",
                "limits",
            ),
        ],
    );
}

pub(super) fn runtime_batch(module: &mut Module) {
    link(module, false, &[Value("deepFreeze")], "@alvin0/ai-agent-sdk-core");
    let types = [Type("ObservationDeliveryAck"), Type("ObservationDeliveryBatch")];
    link(module, false, &types, "@alvin0/ai-agent-sdk-core/observability");
    failure(module);
    runtime(module);
    link(module, false, &[Type("CapturedRuntimeItem")], "./runtime-frame.ts");
    verbatim(
        module,
        "export interface CapturedRuntimeBatch {
  readonly batchId: string
  readonly items: CapturedRuntimeItem[]
  readonly keys: readonly string[]
  readonly payloadHash: string
  readonly acknowledgment: ObservationDeliveryAck
}",
    );
    hooks(
        module,
        &[
            "requireRuntime",
            "deepFreeze",
            "NODE_OBSERVATION_ERROR_CODES",
            "NodeObservationError",
        ],
    );
    let params = &[("batch", "ObservationDeliveryBatch")];
    glue(
        "captureRuntimeJournalBatch",
        params,
        "CapturedRuntimeBatch",
        "runtimeBatch",
    )
    .emit(module);
}

pub(super) fn runtime_recovery(module: &mut Module) {
    recovery_links(module);
    link(
        module,
        false,
        &[Value("parseRuntimeJournalLine"), Type("RuntimeJournalRecord")],
        "./runtime-frame.ts",
    );
    verbatim(
        module,
        "export interface RuntimeJournalRecoveryResult {
  readonly records: readonly RuntimeJournalRecord[]
  readonly truncatedSegments: readonly string[]
  readonly quarantinedSegments: readonly string[]
}",
    );
    let mut names = RECOVERY_HOOKS.to_vec();
    names.push("parseRuntimeJournalLine");
    hooks(module, &names);
    let root = &[("root", "string")];
    surfaces(
        module,
        vec![
            glue(
                "recoverRuntimeJournal",
                root,
                "Promise<RuntimeJournalRecoveryResult>",
                "recoverRuntime",
            ),
            glue(
                "readRuntimeJournal",
                root,
                "Promise<RuntimeJournalRecoveryResult>",
                "readRuntime",
            ),
        ],
    );
}

pub(super) fn recovery(module: &mut Module) {
    recovery_links(module);
    link(
        module,
        false,
        &[Value("ensureSafeRoot")],
        "../common/safe-filesystem.ts",
    );
    link(module, false, &[Value("validObservationEvent")], "./frame.ts");
    link(module, false, &[Type("JournalRecoveryResult")], "./types.ts");
    let mut names = RECOVERY_HOOKS.to_vec();
    names.extend(["ensureSafeRoot", "validObservationEvent"]);
    hooks(module, &names);
    glue(
        "recoverJournal",
        &[("rootInput", "string")],
        "Promise<JournalRecoveryResult>",
        "recover",
    )
    .emit(module);
}

pub(super) fn otel_bridge(module: &mut Module) {
    let core = [
        Value("deepFreeze"),
        Value("freezeCorrelation"),
        Value("isSpanId"),
        Value("isTraceId"),
        Value("safeErrorRecord"),
    ];
    link(module, false, &core, "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[Value("projectLog")],
        "@alvin0/ai-agent-sdk-core/observability",
    );
    let api = [
        Value("ROOT_CONTEXT"),
        Value("TraceFlags"),
        Value("isSpanContextValid"),
        Value("trace"),
    ];
    link(module, false, &api, "@opentelemetry/api");
    let types = [
        Value("OpenTelemetryBridgeError"),
        Type("OpenTelemetryBridge"),
        Type("OpenTelemetryBridgeOptions"),
    ];
    link(module, false, &types, "./bridge-types.ts");
    link(module, false, &[Value("requireRuntime")], "./rust-runtime.ts");
    verbatim(
        module,
        "export { OTEL_SEMANTIC_CONVENTIONS_COMMIT, OpenTelemetryBridgeError } from './bridge-types.ts'
export type { OpenTelemetryBridgeOptions, OpenTelemetryBridge, OpenTelemetryLogger,
  OpenTelemetryLogRecord, OpenTelemetryLogEnabledOptions } from './bridge-types.ts'",
    );
    let names = [
        "requireRuntime",
        "deepFreeze",
        "freezeCorrelation",
        "isSpanId",
        "isTraceId",
        "safeErrorRecord",
        "projectLog",
        "ROOT_CONTEXT",
        "TraceFlags",
        "isSpanContextValid",
        "trace",
        "OpenTelemetryBridgeError",
    ];
    hooks(module, &names);
    let params = &[("options", "OpenTelemetryBridgeOptions")];
    Surface::new(
        "createOpenTelemetryBridge",
        params,
        "OpenTelemetryBridge",
        "createBridge",
    )
    .bridge("requireRuntime", "glue")
    .operation("otelLifecycle")
    .docs(&["Build a mapping-only bridge around caller-owned OpenTelemetry API objects."])
    .emit(module);
}

fn fetch_glue(name: &'static str, params: Params, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("requireRuntime", "glue")
        .operation("fetchObservation")
}

pub(super) fn fetch_options(module: &mut Module) {
    link(module, false, &[Value("abortableDelay")], "./fetch-transport.ts");
    link(module, false, &[Value("requireRuntime")], "./rust-runtime.ts");
    crate::companions::observability_fetch::fetch_options::emit_0(module);
    hooks(module, &["requireRuntime", "abortableDelay"]);
    let params = &[("options", "FetchObservationExporterOptions")];
    fetch_glue("resolveOptions", params, "ResolvedOptions", "resolveOptions").emit(module);
}

pub(super) fn fetch_exporter(module: &mut Module) {
    link(
        module,
        false,
        &[Type("ObservationBoundary")],
        "@alvin0/ai-agent-sdk-core",
    );
    let observability = [
        Value("defineObservationExporter"),
        Type("ExportAck"),
        Type("ObservationBatch"),
        Type("ObservationExporter"),
        Type("ObservationExporterPlugin"),
    ];
    link(module, false, &observability, "@alvin0/ai-agent-sdk-core/observability");
    let options = [
        Value("resolveOptions"),
        Type("FetchObservationExporterOptions"),
        Type("ResolvedOptions"),
    ];
    link(module, false, &options, "./fetch-options.ts");
    let transport = [
        Value("abortableDelay"),
        Value("boundedText"),
        Value("cancelBody"),
        Value("combinedSignal"),
        Value("raceAbort"),
    ];
    link(module, false, &transport, "./fetch-transport.ts");
    link(module, false, &[Value("requireRuntime")], "./rust-runtime.ts");
    verbatim(
        module,
        "export type { FetchObservationExporterOptions } from './fetch-options.ts'",
    );
    let names = [
        "requireRuntime",
        "abortableDelay",
        "boundedText",
        "cancelBody",
        "combinedSignal",
        "raceAbort",
        "defineObservationExporter",
    ];
    hooks(module, &names);
    verbatim(module, "/** A remote-acknowledged exporter using only Fetch and Web streams. */
export class FetchObservationExporter implements ObservationExporter {
  readonly id: string
  readonly supportedBoundaries: readonly ObservationBoundary[] = Object.freeze(['remote-acknowledged'])
  private readonly options: ResolvedOptions

  constructor(options: FetchObservationExporterOptions) {
    this.id = requireRuntime().glue('fetchObservation', ['exporterId', [options]], hooks) as string
    this.options = resolveOptions(options)
  }

  async export(batch: ObservationBatch, signal: AbortSignal): Promise<ExportAck> {
    return requireRuntime().glue('fetchObservation', ['exportBatch', [this.options, batch, signal]], hooks) as Promise<ExportAck>
  }
}");
    let params = &[("options", "FetchObservationExporterOptions")];
    fetch_glue(
        "fetchObservationExporter",
        params,
        "ObservationExporterPlugin",
        "plugin",
    )
    .docs(&["Recommended inert runtime exporter; transport begins only when core exports a batch."])
    .emit(module);
}

pub(super) fn fetch_transport(module: &mut Module) {
    link(
        module,
        false,
        &[Value("waitForSettlement")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(module, false, &[Type("ResolvedOptions")], "./fetch-options.ts");
    link(module, false, &[Value("requireRuntime")], "./rust-runtime.ts");
    hooks(module, &["requireRuntime", "waitForSettlement"]);
    let combined = &[("external", "AbortSignal"), ("timeoutMs", "number")];
    let race = &[("pending", "Promise<T>"), ("signal", "AbortSignal")];
    let delay = &[("milliseconds", "number"), ("signal", "AbortSignal")];
    let bounded = &[
        ("response", "Response"),
        ("options", "ResolvedOptions"),
        ("signal", "AbortSignal"),
    ];
    surfaces(
        module,
        vec![
            fetch_glue(
                "combinedSignal",
                combined,
                "{ signal: AbortSignal; clear(): void }",
                "combinedSignal",
            ),
            fetch_glue("raceAbort", race, "Promise<T>", "raceAbort").generic(),
            fetch_glue("abortableDelay", delay, "Promise<void>", "abortableDelay"),
            fetch_glue("cancelBody", &[("response", "Response")], "Promise<void>", "cancelBody"),
            fetch_glue("boundedText", bounded, "Promise<string>", "boundedText"),
        ],
    );
}

pub(super) fn wait_until(module: &mut Module) {
    link(module, false, &[Value("requireRuntime")], "./rust-runtime.ts");
    link(
        module,
        false,
        &[Type("FlushResult"), Type("Observability")],
        "@alvin0/ai-agent-sdk-core/observability",
    );
    verbatim(module, "export type WaitUntil = (pending: Promise<unknown>) => void");
    hooks(module, &["requireRuntime"]);
    let params = &[
        ("observation", "Pick<Observability, 'flush'>"),
        ("waitUntil", "WaitUntil"),
        ("signal?", "AbortSignal"),
    ];
    fetch_glue(
        "flushObservabilityWithWaitUntil",
        params,
        "Promise<FlushResult>",
        "waitUntil",
    )
    .docs(&["Start one flush and explicitly attach it to an Edge host's lifetime."])
    .emit(module);
}

fn idb(name: &'static str, params: Params, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("requireRuntime", "glue")
        .operation("indexedDbSupport")
}

const IDB_HOOKS: [&str; 3] = [
    "requireRuntime",
    "BrowserObservationError",
    "BROWSER_OBSERVATION_ERROR_CODES",
];

pub(super) fn indexeddb_support(module: &mut Module) {
    link(
        module,
        false,
        &[Type("ObservationExportItem")],
        "@alvin0/ai-agent-sdk-core/observability",
    );
    link(module, false, &[Value("requireRuntime")], "../internal/rust-runtime.ts");
    let types = [
        Value("BROWSER_OBSERVATION_ERROR_CODES"),
        Value("BrowserObservationError"),
        Type("IndexedDbObservationExporterOptions"),
        Type("ItemIdentity"),
        Type("UsageRecord"),
    ];
    link(module, false, &types, "./indexeddb-types.ts");
    verbatim(module, "export { BROWSER_OBSERVATION_ERROR_CODES, BrowserObservationError } from './indexeddb-types.ts'
export type { BrowserObservationErrorCode, IndexedDbObservationExporterOptions, BrowserQueueStats, EventRecord, BatchRecord, ItemIdentity, UsageRecord } from './indexeddb-types.ts'

export const EVENTS_STORE = 'events'
export const BATCHES_STORE = 'batches'
export const META_STORE = 'meta'
export const USAGE_KEY = 'usage'
export const DEFAULT_DATABASE_NAME = 'ai-agent-sdk-observability'
export const DEFAULT_MAX_EVENTS = 50_000
export const DEFAULT_MAX_BYTES = 64 * 1024 * 1024
export const DEFAULT_OPEN_TIMEOUT_MS = 10_000");
    hooks(module, &IDB_HOOKS);
    let open = &[("factory", "IDBFactory"), ("name", "string"), ("timeoutMs", "number")];
    surfaces(
        module,
        vec![
            idb(
                "positiveSafeInteger",
                &[("value", "number"), ("field", "string")],
                "number",
                "positiveSafeInteger",
            ),
            idb("safeDatabaseName", &[("value", "string")], "string", "safeDatabaseName"),
            idb(
                "requestValue",
                &[("request", "IDBRequest<T>")],
                "Promise<T>",
                "requestValue",
            )
            .generic(),
            idb(
                "transactionDone",
                &[("transaction", "IDBTransaction")],
                "Promise<void>",
                "transactionDone",
            ),
            idb(
                "mapDatabaseError",
                &[("error", "unknown"), ("message", "string")],
                "BrowserObservationError",
                "mapDatabaseError",
            ),
            idb(
                "raceAbort",
                &[("pending", "Promise<T>"), ("signal", "AbortSignal")],
                "Promise<T>",
                "raceAbort",
            )
            .generic(),
            idb("openDatabase", open, "Promise<IDBDatabase>", "openDatabase"),
            idb("defaultUsage", &[], "UsageRecord", "defaultUsage"),
            idb("serializedBytes", &[("value", "string")], "number", "serializedBytes"),
            idb(
                "itemIdentity",
                &[("item", "ObservationExportItem")],
                "ItemIdentity",
                "itemIdentity",
            ),
            idb(
                "requiredFactory",
                &[("options", "IndexedDbObservationExporterOptions")],
                "IDBFactory",
                "requiredFactory",
            ),
        ],
    );
}

pub(super) fn indexeddb_transaction(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRuntime"), Type("Callback")],
        "../internal/rust-runtime.ts",
    );
    let support = [
        Value("BROWSER_OBSERVATION_ERROR_CODES"),
        Value("BrowserObservationError"),
        Type("BatchRecord"),
        Type("EventRecord"),
    ];
    link(module, false, &support, "./indexeddb-support.ts");
    verbatim(
        module,
        "export interface BatchEffects {
  readonly events: IDBObjectStore
  readonly batches: IDBObjectStore
  readBatch(id: unknown): Promise<BatchRecord | undefined>
  readEvent(id: unknown): Promise<EventRecord | undefined>
}

type Effects = ReadonlyArray<readonly [string, Callback]>",
    );
    hooks(module, &IDB_HOOKS);
    let write = &[
        ("database", "IDBDatabase"),
        ("stores", "string[]"),
        ("operation", "string"),
        ("input", "unknown"),
        ("message", "string"),
        ("effects", "(transaction: IDBTransaction) => Effects"),
    ];
    let transaction = &[("transaction", "IDBTransaction")];
    surfaces(
        module,
        vec![
            idb("writeTransaction", write, "Promise<T>", "writeTransaction").generic(),
            idb("batchEffects", transaction, "BatchEffects", "batchEffects"),
            idb("acknowledgmentEffects", transaction, "Effects", "acknowledgmentEffects"),
        ],
    );
}

pub(super) fn indexeddb_plugin(module: &mut Module) {
    let observability = [
        Value("defineObservationExporter"),
        Type("ObservationExportItem"),
        Type("ObservationExporterPlugin"),
    ];
    link(module, false, &observability, "@alvin0/ai-agent-sdk-core/observability");
    link(module, false, &[Value("requireRuntime")], "../internal/rust-runtime.ts");
    let exporter = [
        Value("IndexedDbObservationExporter"),
        Type("IndexedDbObservationExporterOptions"),
    ];
    link(module, false, &exporter, "../storage/indexeddb-exporter.ts");
    verbatim(module, "class RuntimeIndexedDbExporter extends IndexedDbObservationExporter {
  stageRuntime(item: ObservationExportItem): Promise<void> {
    return this.stageItem(item)
  }

  exportRuntime(batchId: string, createdAt: string, items: readonly ObservationExportItem[], signal: AbortSignal): Promise<void> {
    return this.exportItems(batchId, createdAt, items, signal)
  }
}");
    hooks(
        module,
        &[
            "requireRuntime",
            "defineObservationExporter",
            "RuntimeIndexedDbExporter",
        ],
    );
    idb(
        "indexedDbObservationExporter",
        &[("value?", "IndexedDbObservationExporterOptions")],
        "ObservationExporterPlugin",
        "runtimePlugin",
    )
    .docs(&["Inert runtime adapter; IndexedDB acquisition starts only in explicit readiness."])
    .emit(module);
}

fn lifecycle(name: &'static str, params: Params, action: &'static str) -> Surface {
    Surface::new(name, params, "() => void", action)
        .bridge("requireRuntime", "glue")
        .operation("observationLifecycle")
}

pub(super) fn browser_lifecycle(module: &mut Module) {
    link(module, false, &[Value("requireRuntime")], "../internal/rust-runtime.ts");
    link(
        module,
        false,
        &[Type("Observability")],
        "@alvin0/ai-agent-sdk-core/observability",
    );
    verbatim(
        module,
        "interface LifecycleTarget {
  readonly visibilityState?: string
  addEventListener(type: string, listener: EventListener): void
  removeEventListener(type: string, listener: EventListener): void
}

export interface BrowserLifecycleOptions {
  readonly document?: LifecycleTarget
  readonly page?: LifecycleTarget
  readonly onFlushFailure?: (error: unknown) => void
}",
    );
    hooks(module, &["requireRuntime"]);
    let params = &[
        ("observation", "Pick<Observability, 'flush'>"),
        ("options?", "BrowserLifecycleOptions"),
    ];
    lifecycle("installBrowserObservabilityLifecycle", params, "browser")
        .docs(&[
            "Opt into best-effort browser lifecycle flushing. Page lifecycle events do not",
            "provide a durability extension, so callers must inspect queue recovery later.",
        ])
        .emit(module);
}

pub(super) fn node_lifecycle(module: &mut Module) {
    link(module, false, &[Value("requireRuntime")], "./internal/rust-runtime.ts");
    link(
        module,
        false,
        &[Type("Observability")],
        "@alvin0/ai-agent-sdk-core/observability",
    );
    verbatim(
        module,
        "export interface NodeLifecycleTarget {
  on(event: 'beforeExit' | 'SIGINT' | 'SIGTERM', listener: () => void): unknown
  off(event: 'beforeExit' | 'SIGINT' | 'SIGTERM', listener: () => void): unknown
}

export interface NodeLifecycleOptions {
  readonly target?: NodeLifecycleTarget
  readonly signals?: readonly ('SIGINT' | 'SIGTERM')[]
  readonly onFailure?: (error: unknown) => void
}",
    );
    hooks(module, &["requireRuntime"]);
    let params = &[
        ("observation", "Pick<Observability, 'shutdown'>"),
        ("options?", "NodeLifecycleOptions"),
    ];
    lifecycle("installNodeObservabilityLifecycle", params, "node")
        .docs(&["Install opt-in Node shutdown triggers and return an idempotent disposer."])
        .emit(module);
}

pub(super) fn append_line(module: &mut Module) {
    link(module, false, &[Value("journalFailure")], "./errors.ts");
    link(module, false, &[Type("SegmentState")], "./types.ts");
    runtime(module);
    hooks(module, &["journalFailure"]);
    let params = &[
        ("segment", "SegmentState"),
        ("line", "string"),
        ("invalidateWriter", "(error: Error) => void"),
    ];
    glue("appendJournalLine", params, "Promise<void>", "appendLine").emit(module);
}

pub(super) fn runtime_effects(module: &mut Module) {
    link(module, false, &[Value("randomBytes")], "node:crypto");
    let fs = [
        Value("lstat"),
        Value("readFile"),
        Value("readdir"),
        Value("stat"),
        Value("unlink"),
        Type("FileHandle"),
    ];
    link(module, false, &fs, "node:fs/promises");
    link(module, false, &[Value("join")], "node:path");
    link(
        module,
        false,
        &[
            Value("atomicWriteJson"),
            Value("ensureSafeRoot"),
            Value("openExclusiveFile"),
        ],
        "../common/safe-filesystem.ts",
    );
    link(
        module,
        false,
        &[Value("requireRuntime"), Type("Callback")],
        "../internal/rust-runtime.ts",
    );
    link(module, false, &[Value("JOURNAL_FILES")], "./config.ts");
    link(module, false, &[Value("journalFailure")], "./errors.ts");
    link(module, false, &[Type("RuntimeJournalOptions")], "./runtime-options.ts");
    link(module, false, &[Value("readRuntimeJournal")], "./runtime-recovery.ts");
    hooks(
        module,
        &[
            "ensureSafeRoot",
            "join",
            "JOURNAL_FILES",
            "readdir",
            "readRuntimeJournal",
            "stat",
            "unlink",
            "lstat",
            "readFile",
            "atomicWriteJson",
            "randomBytes",
            "openExclusiveFile",
            "journalFailure",
        ],
    );
    verbatim(
        module,
        "interface Address { root: string; name: string }
interface Segment extends Address { day: string; handle: FileHandle }
export interface Resources { current: Segment | undefined }",
    );
    let effects = &[("options", "RuntimeJournalOptions"), ("resources", "Resources")];
    glue("runtimeDiskEffects", effects, "[string, Callback][]", "diskEffects").emit(module);
    let fault = &[
        ("raw", "unknown"),
        ("resolve", "(value: unknown) => unknown"),
        ("failure", "unknown"),
    ];
    glue("runtimeJournalFault", fault, "Error", "journalFault").emit(module);
}

pub(super) fn filesystem_effects(module: &mut Module) {
    link(module, false, &[Value("randomUUID")], "node:crypto");
    link(module, false, &[Value("constants")], "node:fs");
    let fs = [
        Value("chmod"),
        Value("lstat"),
        Value("mkdir"),
        Value("open"),
        Value("realpath"),
        Value("rename"),
        Value("unlink"),
        Type("FileHandle"),
    ];
    link(module, false, &fs, "node:fs/promises");
    link(
        module,
        false,
        &[Value("basename"), Value("dirname"), Value("join"), Value("resolve")],
        "node:path",
    );
    link(module, false, &[Value("requireRuntime")], "../internal/rust-runtime.ts");
    link(
        module,
        false,
        &[Value("NODE_OBSERVATION_ERROR_CODES"), Value("NodeObservationError")],
        "./errors.ts",
    );
    hooks(
        module,
        &[
            "requireRuntime",
            "resolve",
            "join",
            "basename",
            "dirname",
            "mkdir",
            "realpath",
            "lstat",
            "chmod",
            "randomUUID",
            "open",
            "constants",
            "unlink",
            "rename",
            "NODE_OBSERVATION_ERROR_CODES",
            "NodeObservationError",
        ],
    );
    let params = &[("operation", "string"), ("input", "unknown"), ("value?", "unknown")];
    let result = "Promise<{ result: unknown; handle: FileHandle | undefined }>";
    glue("filesystemTask", params, result, "filesystemTask").emit(module);
}

pub(super) fn runtime_exporter(module: &mut Module) {
    link(
        module,
        false,
        &[Value("defineObservationExporter"), Type("ObservationExporterPlugin")],
        "@alvin0/ai-agent-sdk-core/observability",
    );
    link(
        module,
        false,
        &[Value("ensureRuntimeRoot")],
        "../common/safe-filesystem.ts",
    );
    link(module, false, &[Value("journalFailure")], "./errors.ts");
    link(
        module,
        false,
        &[Value("captureRuntimeJournalOptions")],
        "./runtime-options.ts",
    );
    let store = [
        Value("RuntimeJsonlJournal"),
        Value("recoverRuntimeJournal"),
        Type("RuntimeJournalRecoveryResult"),
    ];
    link(module, false, &store, "./runtime-store.ts");
    link(module, false, &[Type("JsonlObservationJournalOptions")], "./types.ts");
    runtime(module);
    hooks(
        module,
        &[
            "captureRuntimeJournalOptions",
            "journalFailure",
            "RuntimeJsonlJournal",
            "defineObservationExporter",
            "ensureRuntimeRoot",
            "recoverRuntimeJournal",
        ],
    );
    verbatim(
        module,
        "export type { RuntimeJournalRecoveryResult } from './runtime-store.ts'
export type { RuntimeJournalRecord as RuntimeJournalRecoveryRecord } from './runtime-frame.ts'",
    );
    glue(
        "jsonlObservationExporter",
        &[("options", "JsonlObservationJournalOptions")],
        "ObservationExporterPlugin",
        "runtimeExporter",
    )
    .docs(&["Runtime observation delivery backed by a durable JSONL journal."])
    .emit(module);
    glue(
        "recoverRuntimeObservationJournal",
        &[("rootDir", "string")],
        "Promise<RuntimeJournalRecoveryResult>",
        "recoverRuntimeObservation",
    )
    .docs(&["Verify and recover records written by the recommended runtime exporter."])
    .emit(module);
}
