# Core logic migration

The [file inventory](rust-core-migration.tsv) records the 595 TypeScript source files present under `packages/core/src` at the start of the Core audit. Each row identifies the reviewed source, its Git blob, and the ownership or proposed work recorded at that point. The [current ownership audit](rust-core-ownership-audit.md) follows the updated call sites.

## Source coverage after refinement

The verified `history-registry-final` source contains 613 TypeScript files
under `packages/core/src`. All 595 baseline paths are present. The 18 added
files cover the host adapters and private binding contracts below.

| Area | Added files |
| --- | --- |
| Agent configuration | [Definition checks](../packages/core/src/agent/define/definition-policy.ts) · [Turn bounds](../packages/core/src/agent/loop/turn/bound-policy.ts) · [Compaction settings](../packages/core/src/agent/memory/compaction-policy.ts) |
| Model and output | [Input projection](../packages/core/src/runtime/model-input-policy.ts) · [Model metadata](../packages/core/src/runtime/model-metadata-policy.ts) · [Answer markers](../packages/core/src/agent/mode/support/marker-text.ts) |
| Delivery and privacy | [Checkpoint facts](../packages/core/src/composition/delivery/checkpoint-policy.ts) · [Windowed redaction](../packages/core/src/observation/privacy-redaction.ts) |
| Embedding | [Planner credit](../packages/core/src/composition/embedding/planner-window.ts) · [Space identities](../packages/core/src/embedding/space-identity.ts) |
| Private binding contracts | [Agent config](../packages/core/src/internal/rust-runtime/agent-config.ts) · [Agent definition](../packages/core/src/internal/rust-runtime/agent-definition.ts) · [Delivery checkpoint](../packages/core/src/internal/rust-runtime/delivery-checkpoint.ts) · [Embedding profile](../packages/core/src/internal/rust-runtime/embedding-profile.ts) · [History](../packages/core/src/internal/rust-runtime/history.ts) · [Model policy](../packages/core/src/internal/rust-runtime/model-policy.ts) · [Session](../packages/core/src/internal/rust-runtime/session.ts) · [Text policy](../packages/core/src/internal/rust-runtime/text-policy.ts) |

## First Core pass

| Policy | Rust and host integration | Evidence |
| --- | --- | --- |
| Deep answer markers | Rust recognizes exact, partial and embedded markers, removes them, and selects the UTF-16 suffix to hold across deltas. TypeScript retains the event objects and delivers them in order. | [Rust policy](../rust/core/src/agent_mode/answer/marker.rs) · [Host adapter](../packages/core/src/agent/mode/support/marker-text.ts) |
| Model input admission | Rust chooses projection or the first validation failure for image and document input. Host facts are read lazily in the original order. TypeScript projects the original message objects and constructs public errors. | [Rust policy](../rust/core/src/model_limits.rs) · [Host adapter](../packages/core/src/runtime/model-input-policy.ts) |
| JSON write diagnostics | Rust computes fallback parse offsets, line, column and excerpt bounds after the host parser rejects a write. TypeScript invokes `JSON.parse`, keeps its message and builds the public `ToolError`. | [Rust policy](../rust/core/src/tool_output/json_write.rs) · [Write guard](../packages/core/src/agent/tool/json-write-guard.ts) |
| Inline credential redaction | Rust applied the two credential matching passes with the original UTF-16 and ECMAScript whitespace semantics. This pass used the TypeScript regex above 65,536 code units to bound transfer allocations. | [Rust policy](../rust/core/src/observation_keys/redaction.rs) · [Privacy adapter](../packages/core/src/observation/privacy.ts) |
| Observation delivery | Rust computes checkpoint completion and durability and checks accepted identifier membership and duplicates in each namespace of a prepared batch. JavaScript owns exporters and reads the event namespace before inspecting the run namespace. | [Rust policy](../rust/core/src/delivery/checkpoint.rs) · [Acknowledgments](../packages/core/src/composition/delivery/ack.ts) · [Checkpoint adapter](../packages/core/src/composition/delivery/checkpoint-policy.ts) |

The first pass used private Native revision 5. The loader checks the revision when it selects an installed addon. [Runtime selection](rust-core.md#distribution-and-runtime-selection)

## Verification

The captured source built all 32 SDK packages and a Native carrier. Public JavaScript and TypeScript API parity passed against the original TypeScript SDK at `65bdc1d`. The root suite passed 5,490 tests with two skips. The Core package passed 1,414 tests. Forced Native and forced WASM each passed 453 focused tests. The raw suites passed 130 Core, four wire and four companion tests. Rust tests, generated-interface checks, strict Clippy, lint, package boundaries, and supply-chain checks passed. The exact Core archives passed Native Node and Bun and WASM Node, browser and workerd. [Release evidence](/tmp/sdk-refine-evidence/core-migration-wave-1-release) · [Archive checksums](/tmp/sdk-refine-evidence/core-migration-wave-1-release/archives.sha256)

The live JSON repair fixture starts with a fixed malformed payload to exercise the new diagnostic. On both Native and WASM, the real Codex `gpt-6-luna` model received the Rust-backed error, cited line 3 and column 17 on its repair call, and returned the expected receipt. The fixture confirmed one Rust diagnostic dispatch and exactly one write of the corrected JSON per backend. Each lane made two real provider requests. [Native repair trace](/tmp/sdk-refine-evidence/core-migration-wave-1-release/json-repair-live-native.log) · [WASM repair trace](/tmp/sdk-refine-evidence/core-migration-wave-1-release/json-repair-live-wasm.log)

Fresh installs from the same 33 archives also passed all 15 standard Codex integration cases with `gpt-6-luna` on Native and all 15 on WASM. The archive digests matched again after the live runs. [Native integration log](/tmp/sdk-refine-evidence/core-migration-wave-1-release/live-native.log) · [WASM integration log](/tmp/sdk-refine-evidence/core-migration-wave-1-release/live-wasm.log)

The JSON diagnostic oracle matched original TypeScript on 10,053 inputs per Rust backend. On the 24,003-unit malformed fixture, median diagnostic time was 542.77 µs in TypeScript, 135.21 µs on Native, and 182.25 µs on WASM. The short Native case rose from 5.41 to 5.67 µs. Inline redaction matched the TypeScript regex on 268,737 cases per backend, including one case that exercises the large-input compatibility path. The 256-event acknowledgment took 72.17 µs in TypeScript, 38.80 µs on Native, and 68.05 µs on WASM. A one-event acknowledgment rose from 0.32 µs to 0.77 µs on Native and 1.14 µs on WASM. [JSON measurements](/tmp/sdk-core-agent-migration/json-bench.json) · [Redaction logs](/tmp/sdk-core-inline-privacy-port) · [Acknowledgment measurements](/tmp/sdk-refine-evidence/core-migration-audit/delivery-ack-bench.jsonl)

Core raw WASM grew from 369,529 to 388,978 bytes with these policies. The increase is confined to Core. The macOS release build emitted an existing missing `libLLVM.dylib` warning during debug-info stripping. The Native binary built, packed, and loaded successfully.

## Second Core pass

| Policy | Rust ownership and JavaScript integration |
| --- | --- |
| Session runtime limits | Rust validates captured fields, including error precedence, timeouts and cross-field limits. JavaScript preserves the original spread, object identities and freeze. [Rust limits](../rust/core/src/session/limits.rs) · [Session adapter](../packages/core/src/agent/define/session/config.ts) |
| Agent definitions | Rust checks identifier syntax, blank text and the first invalid scalar bound. JavaScript exposes each getter at its original evaluation point and retains host collection semantics for modality membership. [Rust definition policy](../rust/core/src/agent_mode/definition.rs) · [Definition adapter](../packages/core/src/agent/define/definition-policy.ts) |
| Turn and compaction options | Rust validates the captured turn bounds, and selects compaction defaults and validation order. JavaScript retains reminder callbacks, user-defined string methods and coercion of reflected values. [Turn bounds](../rust/core/src/turn_config.rs) · [Compaction policy](../rust/core/src/compaction_config.rs) |
| Resolved model metadata | Rust chooses the first validation failure for identity, capacity, context policy, reasoning and capabilities. JavaScript supplies lazy facts, preserves getters and executes exact collection and clone operations. [Metadata policy](../rust/core/src/model_limits/metadata.rs) · [Metadata adapter](../packages/core/src/runtime/model-metadata-policy.ts) |
| Diagnostic buffer | Rust holds event sizes and applies FIFO admission, eviction and saturating count rules. JavaScript retains immutable event references and runs serialization before admission. [Rust diagnostics](../rust/core/src/delivery/diagnostics.rs) · [Diagnostic ring](../packages/core/src/composition/diagnostics/ring.ts) |
| Embedding space identities | Rust frames and compares UTF-16 identity fields. JavaScript preserves provider property reads and ECMAScript coercion. [Rust identity](../rust/core/src/embedding/profile.rs) · [Embedding adapter](../packages/core/src/embedding/space-identity.ts) |
| Long inline credential redaction | Rust selects redaction ranges across bounded windows for both credential matching passes. The host passes at most 8,192 UTF-16 units per window and joins the original string slices. Native uses immutable string slices. JavaScript frees the WASM scanner even when finalizers are unavailable. [Rust scanner](../rust/core/src/observation_keys/redaction/stream.rs) · [Scanner adapter](../packages/core/src/observation/privacy-redaction.ts) |

The second pass uses private Native revision 6. The architecture still uses the shared Rust crate and the existing Native and WASM selection paths.

### Second-pass verification

The exact captured source passed public API parity across all 32 packages against `65bdc1d`. The root suite passed 5,512 tests with two skips, the Core package passed 1,416, and forced Native and WASM each passed 564 focused tests. Raw ABI suites passed 132 Core, four wire and four companion contracts on Node. Bun also passed all 132 Core contracts. Rust passed 206 unit and three host tests. Root and generated-interface typechecks, strict host and WASM Clippy, lint, architecture, supply-chain checks and packed Core passed. The packed Core suite exercised Native on Node and Bun and WASM on Node, Chromium and workerd. [Exact archive verification](/tmp/sdk-refine-evidence/core-migration-wave-2-final) · [Archive checksums](/tmp/sdk-refine-evidence/core-migration-wave-2-final/archives.sha256)

The sealed source reproduced 10,190 TypeScript configuration records per backend. Native and WASM each executed 2,817 session calls, 1,009 definition-bound calls, 2,539 turn-bound calls and 2,468 compaction-config calls in that replay. Both also matched an extended 10,197-case configuration corpus, 11,195 resolved metadata cases, 8,015 embedding identity cases, and the diagnostic FIFO and reentry trace with 27,502 record calls. Long redaction matched 1,185 TypeScript cases per backend, including a separate WASM run with finalizers disabled. The maximum transfer was 8,192 code units and the observed WASM linear memory increase was 64 KiB. [Configuration checksums](/tmp/sdk-refine-evidence/core-migration-wave-2-final/config-oracle.sha256) · [Recorded replays](/tmp/sdk-refine-evidence/core-migration-wave-2-final/replay)

The real Codex configuration fixture rejected `maxTurns: 0` and an equal reserve and total token budget before any fetch. The accepted session made one real `gpt-6-luna` request per backend and returned `CORE_SESSION_POLICY_OK_36`. The trace recorded the Rust limit, metadata, turn and compaction paths on Native and WASM. [Native configuration trace](/tmp/sdk-refine-evidence/core-migration-wave-2-final/session-policy-live-native.log) · [WASM configuration trace](/tmp/sdk-refine-evidence/core-migration-wave-2-final/session-policy-live-wasm.log)

The standard Codex integration suite passed all 15 cases with `gpt-6-luna` on each backend from the same installation. All 33 archive digests matched after the offline and live runs. [Native integration](/tmp/sdk-refine-evidence/core-migration-wave-2-final/live-native.log) · [WASM integration](/tmp/sdk-refine-evidence/core-migration-wave-2-final/live-wasm.log)

Core raw WASM grew from 388,978 to 425,644 bytes. Isolated paired measurements record the cost of the additional binding dispatch. Native median session-limit validation was 1.72 µs versus 0.25 µs for TypeScript, and resolved model metadata was 7.52 µs versus 4.99 µs. WASM measured 0.82 and 6.04 µs respectively. For a plain 142K-unit redaction input, TypeScript took 87 µs, Native 516 µs and WASM 1,163 µs. The Native immutable string transfer reduced the initial Rust typed-array implementation from roughly 7.7 ms. [Session samples](/tmp/sdk-core-limits-migration/bench.json) · [Metadata samples](/tmp/sdk-core-model-metadata.OrEnav/bench.jsonl) · [Redaction samples](/tmp/sdk-core-redaction-long.ngBRRA/perf-final.jsonl)

## Remaining Core work

The current source still has all 595 baseline paths and 18 added Core
TypeScript files. The count covers facades, host operations, and compatibility
implementations. It measures source coverage, while the ownership review
below follows the production call sites.

| Area | Decisions already routed to shared Rust | Decisions or host work still in TypeScript |
| --- | --- | --- |
| Turn and tool execution | Turn lifecycle, round and post-tool precedence, scheduling, reservations, repeat counts and cycles, repeat-limit eligibility, argument fingerprints, and budget reminders. | Provider streams, hooks, clocks, cancellation, approval and execution, and result identity. TypeScript uses the eligibility flags to prepare dispatch and decide which existing result objects can be recovered. [Rust turn driver](../rust/core/src/execution.rs) · [Dispatch preparation](../packages/core/src/agent/loop/turn/dispatch-preparation.ts) |
| Agent definitions and deep mode | Definition validation, session bounds, provider/model selection, completion gates, answer directives, completion markers, and detection of newly committed task input. | Invocation option inheritance, sessions, user input brokers, hooks, and published messages. Custom history views keep their own array and getter semantics. [Definition adapter](../packages/core/src/agent/define/definition-policy.ts) · [Answer policy](../rust/core/src/agent_mode/answer.rs) · [Steering query](../packages/core/src/agent/mode/support/marker.ts) |
| History and memory | History visibility and admission indexes, detached metadata validation, persisted replacement projection, memory capacity and IDs, compaction, and retained text windows. | The raw frozen log and public payloads, getters, transactions and commits, unresolved legacy views, and custom pruning or snapshot callbacks. [History index](../rust/core/src/history.rs) · [History host](../packages/core/src/agent/history/history.ts) · [Memory host](../packages/core/src/agent/memory/memory.ts) |
| Context and embeddings | Captured context costs, section reconciliation, embedding limits, profile identity, batch/usage budgets, and numeric predicates. | Opaque objects and schemas, provider/cache callbacks, actual vector permutation and traversal, and result object identity. [Token estimation](../packages/core/src/agent/memory/token-estimator.ts) · [Embedding validation](../packages/core/src/embedding/validation.ts) |
| Tools, model metadata, and reports | Eligible captured output-schema trees, retry and stream admission, resolved model rules, accounting counters and rollups, redaction and diagnostic budgets. | Dynamic schema traversal, nested program declarations and grant projection, validation of the published model catalog, reports, errors, and telemetry callbacks. [Schema adapter](../packages/core/src/agent/tool/output-schema-tree.ts) · [Catalog metadata](../packages/core/src/runtime/model-metadata.ts) · [Program grants](../packages/core/src/agent/tool/program-grant.ts) |
| Team and delivery | Team scheduling and admission, dependency and wait graphs, mailbox decisions, receipt claims, and delivery checkpoint and retry decisions. | Worker objects, real communications and task scheduling effects, progress publication, and exporter calls. [Team policy](../rust/core/src/interop/managed_team.rs) · [Team host](../packages/core/src/agent/team/team-coordination.ts) |

The catalog audit reproduced an existing gap between the values validated
and the values published. The original TypeScript SDK and both Rust backends
accepted 48 serialized bytes and published 4,136 bytes under a 1,024-byte
limit when given a custom serialization hook. Mutation between property reads
could also publish duplicate IDs or an inconsistent envelope. Keep catalog
validation on the host until a detached boundary can preserve the order of
serialization, provider getters, row validation, and cloning. The previous
per-row prototype raised Native latency by about 80% for a 256-model list.
[Catalog publication reproduction](/tmp/sdk-model-catalog-publication.sSigPI/published-shape-before.jsonl) ·
[Prior catalog timings](/tmp/sdk-core-model-catalog.aqcqqM/catalog-bench.json) ·
[Package audit](rust-package-audit.md)

The current SDK delegates captured session limits, agent definition bounds, turn bounds and compaction settings to Rust where available. JavaScript retains option reads and public errors. History admission checks a detached over-budget append against forked validation indexes so the original admission error takes precedence and the committed indexes stay intact. [Configuration owners](rust-core-ownership-audit.md#agent-runtime) · [History append](../packages/core/src/agent/history/history.ts#L159)

The provider registry stores adapter identity and insertion order in one JavaScript map. Rust retains configured model selection and the raw topology binding. [Host registry map](../packages/core/src/runtime/registry-topology.ts) · [Rust selection and topology](../rust/core/src/registry_topology.rs)

The isolated integration-completeness candidate matched 1,500 original TypeScript inputs per backend. It increased the four-row median from 4.07 µs to 6.37 µs on Native and 4.89 µs on WASM. The isolated program-grant candidate matched 5,002 output and getter traces per backend. Both candidates remain outside the refinement. [Integration completeness verification](/tmp/sdk-refine-evidence/core-migration-audit/integration-completeness-verification.md) · [Program grant candidate](/tmp/sdk-core-program-migration/program-grants.patch)

### Raw history steering

Deep-mode completion and draft invalidation consult the raw journal. Rust
maintains the latest input from a user, another agent, or an A2A peer. The
host passes a batch of source tags for the required portion of the journal
on the first query. Later queries send only newly needed positions or read
the cached result. Positions come from the committed array, including
entries hidden from the model by a surface replacement. Applications still
own history payloads, cloning, provider callbacks and public projections.
Histories created through a custom clone, history readers with their own
`entries()` method, and older carriers keep the original scan.
[Shared history policy](../rust/core/src/history.rs) ·
[Journal adapters](../packages/core/src/agent/history/journal-indexes.ts) ·
[Steering contract tests](../tests/unit/history-steering.spec.ts)

### Unanswered input at turn end

The terminal check and the steering check share the same Rust history
window. Terminal recovery compares the latest human user and assistant
entries. Delegated and A2A inputs still count for steering. The host checks
queued input first and captures a bounded suffix of the committed raw log.
Rust can ask for earlier ranges when the suffix lacks a needed entry. The
terminal index uses raw positions only when the captured sequence values
agree with those positions. Custom history views, irregular sequences,
older carriers and short cold histories retain the existing host scan.
[Shared history policy](../rust/core/src/history.rs) ·
[Terminal lookup](../packages/core/src/agent/loop/turn/terminal-answer.ts) ·
[Compatibility tests](../tests/unit/history-terminal-answer.spec.ts)

### Repeat-limit eligibility

The shared streak planner now calculates whether each model-order tool call
reaches the repeat limit. The optional Native and WASM binding returns one
aggregate flag and one byte per call, using the same streak iterator as the
retained count binding. TypeScript still interns exact string keys, selects
original call IDs, and runs recovery and dispatch. An older carrier or a
host with modified typed-array selection uses the count path.
[Shared repeat policy](../rust/core/src/repetition.rs) ·
[TypeScript adapter](../packages/core/src/agent/loop/turn/repetition.ts)

Across 64 fixtures per backend, the new binding produced the same aggregate
and per-call decisions as the previous planner. Each projection still
crosses the binding once. The return falls from 8 bytes per call to one
byte per call plus one, or from 256 to 33 bytes for 32 calls. A focused
one-call adapter measurement increased by about 54 ns on Native and 55 ns
on WASM. At 32 calls, Native moved by +1.0% and WASM by −2.1% in the
paired comparison. A separate 28,000-turn replay before the Clippy-only
change to the aggregate-byte write preserved the same 38
events per turn and measured throughput changes from −1.64% to +1.55%
against the preceding release across both backends and concurrency settings.
[Focused adapter measurement](/tmp/sdk-repeat-admission-v2.oYw4HW/README.md) ·
[Public turn comparison](/tmp/sdk-refine-evidence/core-repeat-admission/verification/turn-macro-summary.json)

The Core and Darwin arm64 Native archives are the only changes
among the 33 sealed archives. The private ABI stays at version 6. The
Core WASM binary grows by 1,042 bytes. The preceding 31 package archives
and seven companion WASM payloads retain their digests.
[Final archive evidence](/tmp/sdk-refine-evidence/core-repeat-admission-final/verification/archive-delta.json)

The new Core paired with the preceding carrier kept Native selected and used
the count binding. The rebuilt carrier used the new planner. Overriding
the typed-array `some` method returned to using counts. All three cases
executed the tool once, recovered the duplicate result, and completed
the turn. [Old carrier and override checks](/tmp/sdk-core-repeat-compat.Kp81qI/manifest-digests.log)

The packed SDK from before the Clippy-only adjustment passed the stock dependent-tool Codex test on both
Native and WASM. Each backend made three real `gpt-6-luna` generation
requests, used the first tool's receipt in the second call, and returned
`RESULT=364` with authoritative usage. All archive and stock fixture hashes
matched before and after the runs.
[Dependent-tool audit](/tmp/sdk-core-repeat-codex-tool.BNORJT/combined-summary.json)

The checked seal also passed the stock streaming case on Native and WASM,
with one real `gpt-6-luna` generation and one catalog request returning
HTTP 200 per backend. All 33 archive and fixture hashes matched.
[Checked seal live audit](/tmp/sdk-core-repeat-checked-codex.79VdLV/combined-summary.json)

Both actual workerd registries passed the checked seal's multi-package
runtime, stream, and cancellation checks. Next.js production passed the
Node contract and Edge projection on both bundlers. The full Next.js Edge
turn reproduced the original TypeScript SDK's missing `AbortSignal.any`.
[Checked seal Edge matrix](/tmp/sdk-refine-evidence/edge-production-qa/core-repeat-admission-checked-node22/verification.md)

The checked source passed 209 Rust unit tests and three host tests, strict
Clippy on the host and WASM, and all 138 raw binding tests on both Node and
Bun. The final TypeScript typecheck fix changes one source map and preserves
all JavaScript, Native and WASM runtime bytes from that checked seal.
Both exact MSVC carriers cross-built and their final offline Windows bundles
verified. Native execution on Windows x64 and ARM64 remains open.
[Final runtime byte comparison](/tmp/sdk-refine-evidence/core-repeat-admission-final/verification/typecheck-fix-artifact-compare.json) ·
[Raw Native and WASM bindings on Node](/tmp/sdk-refine-evidence/core-repeat-admission-checked/verification/raw-node.log) ·
[Windows Native bundle](/tmp/sdk-refine-evidence/core-repeat-admission-final-windows.8G5ACL/windows-native-runbook.tar.gz)

The final archive also passed all six macOS and Linux Native rows. Node and
Bun each exercised eight public fixtures per row. The installed-carrier
checks additionally exercised the new planner with offset typed-array views,
threshold crossings, empty batches, NaN, and infinity. The x64 macOS and
Linux rows used Rosetta and Docker emulation, respectively.
On Linux ARM64 with glibc 2.31, the final SDK recovered from the existing
`GLIBC_2.33` carrier requirement by loading WASM. Core and all four protocol
fixtures passed, including the new repeat planner on the Core WASM path.
[Exact final macOS and Linux matrix](/tmp/sdk-refine-evidence/core-repeat-admission-final-host-carriers/verification/runtime-summary.tsv) ·
[Exact glibc fallback](/tmp/sdk-refine-evidence/core-repeat-admission-final-glibc.WCMcoP/old-glibc-2.31-parity.log)

The final archive passed the ordinary package suite, API and declaration
checks, strict offline installation of all 33 packages, and all 31 packed
runtime checks. On the checked seal with the same runtime bytes, the
default, forced Native, and forced WASM root suites each passed 5,564 tests.
Both forced package suites passed 2,955 tests with three Windows-only skips.
The separate QuickJS runs each passed 11 tests. The isolated session-retention
fixture and the serial ordinary package suite passed after a concurrent
package run failed the retention assertion.
[Combined verification](/tmp/sdk-refine-evidence/core-repeat-admission-final/verification/verification-summary.json)
