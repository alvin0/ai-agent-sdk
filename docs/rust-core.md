# Rust core and JavaScript hosts

The SDK keeps its TypeScript package entry points. The portable Rust crate supplies turn sequencing,
model and tool decisions, memory policies and stream processing. Both bindings call that crate in
process. A Rust application can depend directly on the crate and supply its own host.
[Shared core](../rust/core/src/lib.rs) · [JavaScript entry points](../packages/core/package.json)

**Where this goes.** The core is becoming an SDK that a Rust application uses without JavaScript, and the
TypeScript SDK becomes one binding of it. The plan is in [rust-core-first.md](plans/rust-core-first.md), the
acceptance in [rust-standalone-acceptance.md](plans/rust-standalone-acceptance.md).

What a Rust application has today in `ai-agent-sdk` (`rust/host`): typed agents, sessions, streams, models and
tools with budgets, time limits, cancellation and a decision about failed requests, a session that can be saved and
restored, hooks, approvals, a store and compaction on request, a `Team` with a lead and workers that call tools, a
`Runtime` that several agents share, with model routes, failover, total usage, an observer and spans, an HTTP provider
for four wire formats (one feature each) with retry, and typed embeddings. All of it runs on Tokio.
[The team example](../rust/consumer/examples/team.rs) needs no network. What it does not have yet: compaction that
starts by itself, a spill store for large tool results, and the logins of Codex and Copilot. The sections below
describe the JavaScript binding. Embeddings are its first part that works as a thin binding: TypeScript reads the input once, the engine
decides, TypeScript performs. Creation, run and stream of a session and the HTTP call of a provider follow the same
pattern since 2026-12-29.

## Ownership in a turn

The Core agent starts one Rust lifecycle task per turn. Rust requests named host operations to
start the turn, read a model round, dispatch tools, run completion hooks, and publish the outcome.
It also orders recovery, failure reporting, and cleanup. JavaScript awaits the original callback or
iterator and returns the feedback for the next transition. Messages, stream events, and tool results
stay in their original JavaScript representation. Host exceptions use the task's error handles.
[Turn lifecycle](../rust/core/src/agent_loop/mod.rs) · [Host adapter](../rust/core/src/js_glue/session/flow.rs)

| Area | Shared decisions and state | Host responsibilities |
| --- | --- | --- |
| Agent definitions and sessions | Definition validation, session startup and resume, run admission, compaction and hook ordering | JavaScript callbacks, session resources, traces and public run handles |
| Agent execution | Turn phases, continuation, yield, round disposition, tool and token budget reminders, exhaustion, finalization, deep-mode completion, draft replay and submission admission | Provider calls, hooks, history writes, teardown and event delivery |
| Tools, skills and permission | Segment scheduling, budget tickets, repeat detection, approval, skill catalog admission, evidence selection and captured output-schema decisions | Concurrent JS promises, interceptors, approval broker, tool bodies, schema property access and result identity |
| Stream and usage | Terminal ordering, event and byte limits, wire block lifecycle, block projection, normalized counters, usage requirements, and run ledger operation lifecycle and limits | Async iterators, event serialization, estimator callbacks, error construction, observation spans and report objects |
| Memory and history | Admission by capacity, generated IDs, pinned memory priority, compaction budgets, journal positions and byte totals, content validation, surface replay, and image retention queues and metrics | Structured cloning, locale comparisons, JavaScript payload identity, storage adapters, clocks and image placeholder callbacks |
| Agent collaboration | Mailbox reservations, local wake execution and acknowledgment, managed join sequencing, dependency release, batch admission, join phases, result claims, settlement order, bounded archives, progress decisions and write-scope conflicts | Transport clients, worker instances, timers, immutable records and callbacks |
| Model failover and retries | Ready-member order, cooldown generations, stale-success handling, model limit precedence, retry admission, reasoning-prefix commitment and replay, backoff and attempt usage attribution | Provider instances, async iterator cleanup, clocks, random source, observers, original chunks and provider errors |
| Embedding request and cache policy | Input and response validation, cache keys and entry admission, provider ID and route claims | Provider and cache callbacks, JavaScript input capture, public errors and frozen result arrays |
| Embedding batches | Batch limits, dispatch windows, retry admission and delays, cancellation, first-failure selection, usage coverage and output ordering | Adapter and cache calls, estimator and observation callbacks, provider getters and original vector arrays |
| Composition lifecycle | Lease admission, seal, settlement, close quiescence, provider activation and rollback, startup and shutdown sequencing | Abort signals, deadlines, resources, observers and promise settlement |
| Composition options and persistence | Agent, invocation, team, and owner option admission, memory-store validation and persistence outcomes, tool-source snapshot admission | Callback receivers, stores, schemas, signals and SDK error classes |
| Model catalog and registry | Static, fresh and stale catalog selection, backoff, revisions, live route ordering and configured model selection | Frozen catalog snapshots, provider objects and callbacks, shared promises and per-waiter cancellation |
| Observation delivery | Capacity and priority eviction, protected usage, batch sizes, best-effort delivery under pressure, partial acknowledgment and retry decisions | Event identities, exporter responses, clocks and callbacks |
| Provider wire protocols | Request serialization and SSE translation for Responses, Chat Completions, Anthropic Messages and Gemini Interactions | Async iteration, transport and error rehydration |
| Trace and observation privacy | Span lookup in stream order, recursive content and secret policy, event validation and size limits, usage counters and projections | Property access, JavaScript date parsing, opaque payloads and callback receivers |

The JavaScript layer waits for consumer demand and routes the run's abort signal through model and
tool execution. Dropping a turn's host stack releases its per-turn binding handles. Strings whose
code-unit identity matters use UTF-16 across the boundary. Bulk operations pass numeric metadata
and use indexes to select values from the host's existing objects.
[Tool admission](../packages/core/src/agent/loop/admission.ts) · [Binding contracts](../packages/core/src/internal/rust-runtime/index.ts)

The block assembler keeps first-seen order, open block text, closure, and replay selection in
Rust. The host retains provider-owned blocks and finish metadata by reference. Rust releases
its state borrow before requesting a getter so that a getter can reenter the assembler.
The turn pump uses Rust-granted admission windows to preserve consumer backpressure.
[Block assembly](../rust/core/src/leaf/assembly.rs) · [JavaScript facade](../packages/core/src/stream/assembler.ts)

Round results use Rust masks for default text phases, forced-answer phase boundaries, explicit
answer text and tool removal after call validation fails. JavaScript reads the reverse boundary,
then classifies raw blocks in forward order. The host applies changes as it encounters each block
and rereads phases when a reply has no explicit answer. Those reads can run provider getters, object
spreads and string operations. Tool-call and route occurrence scans use Rust for string identity.
The host preserves UTF-16 keys, interleaves route validation with adapter callbacks, and keeps
opaque values returned by mutable tool-call getters in a JavaScript set.
[Round content](../packages/core/src/agent/loop/turn/content.ts) · [Block projections](../rust/core/src/protocol/blocks.rs)

Some decisions need more than a flat argument list. Deep-mode completion can read a user-defined
getter, consult a tool catalog, or update a retry count. Rust requests these facts from the host
in evaluation order and stops reading as soon as it has a decision. The binding propagates the
original thrown JavaScript value. Catalog publication uses a different boundary. Rust resets
backoff and allocates a revision before the host formats timestamps, then commits the good
generation only after the host constructs the snapshot. An invalid clock can consume a revision
while preserving the previous good snapshot.
[Completion policy](../rust/core/src/agent_mode.rs) · [Cache policy](../rust/core/src/catalog_cache.rs)

The four protocol packages, A2A, MCP and sandbox each install a private runtime. A2A and MCP use
the current Core release for integration evidence and task execution. Node and Bun share the SDK's native
carrier. Each universal package uses its own feature-specific WASM in browser and workerd builds.
A2A requires Rust and ships embedded WASM for Node hosts without a matching native carrier. Sandbox can be installed without Core and requires a native
or WASM runtime. The core WASM build includes the four wire codecs for provider HTTP streaming.
The companion protocols still use separate builds.
[Protocol features](../rust/wasm/Cargo.toml) · [Cross-version packed checks](../scripts/test-packed-protocol.mts)

## Distribution and runtime selection

| Consumer | Entry selected by package exports |
| --- | --- |
| Node and Bun | A Node-API addon in an exact-version optional npm package for the host OS, CPU and Linux libc. Worker threads, hosts with Node-API 9 (Node before 22.14) and other realms (`vm` contexts, Jest, the `vm` pools of Vitest) use the WASM of the package, and so does a host without the addon. There is no TypeScript implementation behind it: a host without WebAssembly gets an error that names the package. |
| Cloudflare Workers | The `workerd` condition imports a compiled WebAssembly module as an asset and passes it to wasm-bindgen's synchronous initializer. |
| Browser, Deno and generic ESM | The web facade inflates an embedded gzip copy of the WASM with `DecompressionStream` and instantiates it when the host permits compilation. Deno reads the binary file when it has permission. A page whose CSP lacks `'wasm-unsafe-eval'`, or an engine without WebAssembly, cannot run the SDK: the first call reports "requires a Rust runtime". |
| Next.js Edge | The `edge-light` condition imports the precompiled Rust WASM with `?module` and instantiates it synchronously. Initialization failure aborts package loading. |
| Rust | Add a dependency on `ai-agent-sdk` (`rust/host`). `Agent::builder` and `EmbeddingModel::builder` run on Tokio, see the crate documentation and [the consumer](../rust/consumer/README.md). A host with an event loop of its own uses the typed session or the embedding engine of `rust/core`. |

### Who releases an engine

The native add-on frees an engine when its wrapper is unreachable. WebAssembly needs a release at a defined point,
because its memory never shrinks and a call on a freed handle ends in "null pointer passed to rust".

| Engine | Released by |
| --- | --- |
| Session | `close()`, after `SessionEnd` and the checkpoint. A program whose nested call is still open keeps it until the last receipt |
| Team | the finalizer of its wrapper. The public team, its queue and a detached lead can all still use it after `dispose()` |
| Team member | the settlement of the worker, or `reset()` and `close()` of the lead |
| Direct run | the end of the run, after its input, effects and stream are cleaned up |
| History and memory | the application. After `close()` or `reset()` a session leaves a detached copy to them |

A host without `FinalizationRegistry` (Cloudflare Workers with a compatibility date before 2025-05-05) uses the
second of `lead.close()` and `team.dispose()` for a team. Some callback wrappers cannot be released there, so the memory
grows by about 1 KB per run.
[Engine handles](../rust/core/src/js_glue/engine_handles.rs)

Agent definitions, sessions, hooks, modes, teams, composition, model registry, retry and failover,
Core tools, memory, skills, observation, history, accounting, and the migrated Core leaf APIs
require a Rust runtime.
Rust is also required by the Node policy adapters, decision adapters, embedding calls, the four
protocol packages, the migrated providers, A2A, MCP, sandbox, Code Mode, testkit, and observability
companions. Missing-runtime errors name the affected package. The protocol WASM translators free
each handle explicitly when iteration ends, including in hosts without finalizers.

Each Node entry checks the addon's ABI revision for its own package before installing it.
A carrier built without a particular codec can still serve Core and its other codecs. The
missing codec follows its normal fallback path. Node reads the WASM binary from the installed package
and keeps the compiled module on `process`, so every realm of the process compiles it once. An application that is bundled
into one file uses a gzip copy behind a literal CommonJS import that bundlers relocate with the application.
[Node loader](../scripts/rust-build/loaders/node.mjs) · [Native ABI](../rust/native/src/lib.rs)

Core requires revision 998 for the current private bindings. Responses and Gemini Interactions require
revision 4, Chat Completions revision 5, Anthropic Messages revision 3, A2A revision 907, MCP revision 904
and Sandbox revision 906. The numbers stand in `native_sdk_abi` and in `scripts/rust-build/common.mts`, which must agree.
The revision check selects the packaged WASM when the same-version carrier has a mismatched ABI. Each package
negotiates independently in a mixed installation.
[Carrier compatibility checks](../scripts/test-packed-protocol.mts) · [Native input handling](../rust/native/src/typed_array.rs)

The eight carrier manifests cover macOS and Windows on x64 and arm64, and Linux on x64 and arm64
for both glibc and musl. Consumer installations unpack binaries. Only maintainers building artifacts
need Rust. The release workflow builds and tests carrier tarballs before packaging the core and
checks the package versions before publishing. [Target manifest](../scripts/rust-build/platforms.json)
· [Release workflow](../.github/workflows/release.yml)

The installed SDK selected native code on macOS arm64, on macOS x64 under Rosetta, and inside
arm64 and x64 Linux containers with glibc 2.36 and musl. On an arm64 glibc 2.31 fixture, the
dynamic linker rejected the GNU binary and the SDK completed a turn operation using WASM.
The CI matrix requires the installed-carrier canary and all eight Rust-backed package checks
for each target. macOS and Windows rows use matching GitHub-hosted runners. Linux rows use
matching CPU architectures, with Alpine Node.js for musl. CI and release share the carrier
matrix. [Carrier checks](../scripts/test-native-carrier.mts) · [Packed SDK checks](../scripts/test-packed-native-sdk.mts)
· [Carrier workflow](../.github/workflows/native-carriers.yml)

The Windows carriers link the Microsoft Visual C++ v14 runtime. For standalone
Windows hosts, use a Redistributable matching the carrier architecture at least
as recent as its MSVC build tools. Run the installed-carrier canary to verify
runtime dependencies after starting Node.
[Microsoft Visual C++ Redistributable requirements](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist?view=msvc-170)

This follows SWC's distribution model of prebuilt platform binaries. The SDK uses napi-rs
for the Node-API interface and wasm-bindgen's web target for browser-compatible ES modules.
Public TypeScript declarations ship in the SDK packages. The Core pilot generates selected
modules from Rust. CI compares the published surface to the archived SDK and type-checks
the generated WASM interfaces against the private binding contracts.
[Public type generation](rust-typegen.md)
[SWC binary distribution](https://swc.rs/docs/getting-started) · [napi-rs packages](https://napi.rs/docs/introduction/simple-package)
· [wasm-bindgen deployment targets](https://wasm-bindgen.github.io/wasm-bindgen/reference/deployment.html)

## Building from source

Use the project's pinned pnpm and a supported Node runtime. CI uses Rust 1.99.1. Install the WASM
target for the selected toolchain and match the CLI to the wasm-bindgen version in the lockfile.

```sh
pnpm install --frozen-lockfile
rustup target add wasm32-unknown-unknown
cargo install --locked wasm-bindgen-cli --version 0.2.130
pnpm rust:artifacts
pnpm workspace:build
pnpm build:cli
```

`WASM_BINDGEN` can point to a verified CLI executable. The build checks its version. Prepare the Rust
artifacts before running the SDK from a development build. For release verification, exercise the
packed binaries explicitly.
The strict packed matrix uses Bun, Chromium and the workspace's pinned Wrangler alongside Node.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo test --locked -p ai-agent-sdk-core --all-features
cargo clippy --locked -p ai-agent-sdk-wasm --target wasm32-unknown-unknown -- -D warnings
pnpm check:rust-boundaries
cargo deny --locked check
native_tarball=$(node scripts/pack-rust-native.mts artifacts/native)
pnpm --filter @alvin0/ai-agent-sdk-core test:pack "$native_tarball"
```

The strict packed test checks which implementation ran and deploys the packaged Worker to the local
workerd process. It also checks the Wrangler build output for the WASM asset and native imports.
CI retains the original tests and package boundary checks. See the separate results for platform
coverage, timings, artifact sizes, and the original suite.
[Packed checks](../packages/core/scripts/test-packed.mts) · [Build and benchmark evidence](rust-baseline.md)

After building the Rust artifacts, workspace, and CLI above, run the root suite with each Rust
backend selected. The full suite requires observed calls into Core, the four codecs and the three companion bindings.

```sh
PYTHON=python3 pnpm test:rust-runtime native
PYTHON=python3 pnpm test:rust-runtime wasm
```

Add a test filename or path after the backend to run a subset and see its dispatch counts.
The forced runs follow the root Vitest exclusions, and child processes select their backend
through the ordinary package loader. CI restores the same compiled workspace for both runs.

To exercise Core, the four protocols, MCP and sandbox in one Worker, run the combined fixture
after building the packages. Pass `--tarballs DIR` to use seven existing release archives. An optional
`--output-dir` saves the tested files in its `bundle/` subdirectory and requires an empty directory.

```sh
node scripts/test-packed-worker-matrix.mts --output-dir "$(mktemp -d)"
```

The fixture preserves module filenames, checks the seven emitted WASM files against the installed
packages by SHA-256, then runs the deployment output over HTTP using both the legacy and the new
workerd module registries. Each protocol has its own WASM asset name so a bundler can retain the
original filenames when it combines the packages. The Windows jobs also install the Node-only A2A package and the matching native addon.
[Combined Worker](../scripts/test-packed-worker-matrix.mts) · [Windows consumer](../scripts/test-packed-native-sdk.mts)

The Rust application interface is independently packaged using
`cargo package -p ai-agent-sdk-core`. The resulting crate contains the source, license and direct
host tests. [Rust consumer guide](../rust/core/README.md)

## Block close benchmark

The same chunks ran through the archived TypeScript SDK, a compiled two-call checkout, and the
one-call build on Node 24.9.0 and macOS arm64. Each sample assembles 2,000 streams. The script checks
block order and object identity, warms up with 300 streams, and reports the median of seven samples.
Each block ends with an authoritative payload and one late delta. The measurement covers assembly
and a final block read. [Benchmark script](../scripts/benchmark-rust-block-assembly.mjs)

| Blocks / deltas per block | Original TS | Compatibility TS | Native, two calls | Native, one call | WASM, two calls | WASM, one call |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 16 / 64 | 21.44 / 29.80 | 19.30 / 27.23 | 30.88 / 38.89 | 25.50 / 33.24 | 21.86 / 31.52 | 21.91 / 30.20 |
| 64 / 2 | 11.33 / 21.27 | 12.08 / 21.96 | 49.77 / 58.12 | 33.04 / 43.82 | 17.58 / 29.90 | 15.84 / 27.74 |

Values are elapsed milliseconds / process CPU milliseconds. In the close-heavy case, the Native
one-call path reduced elapsed time by 34% and CPU time by 25% relative to its two-call version.
It took 2.9 times the original TypeScript elapsed time, about 0.17 microseconds extra per closed
block in this workload. The WASM one-call path was within 3% of the original elapsed time in the
delta-heavy case and took 1.4 times the original elapsed time in the close-heavy case.

To repeat the close-heavy Native case, run this after building the artifacts.

```bash
node --expose-gc scripts/benchmark-rust-block-assembly.mjs packages/core/dist-node/index.js 2000 64 2
```

## Current migration boundary

The package inventory maps the workspace entry points. The Core migration ledger tracks each
reviewed source file and the portable logic that remains.
The live-provider report records which operations reached the signed-in provider.
[Package inventory](rust-package-audit.md) · [Core ownership](rust-core-ownership-audit.md) ·
[Core migration ledger](rust-core-migration.md) · [Signed-in provider tests](rust-live-providers.md)

The MCP client uses its companion runtime for startup fallback, authorization decisions, catalog
selection and limits, HTTP redirect security, cleanup reporting, and result rendering. The MCP server
uses the Core runtime for request limits and SDK tool result processing. Both packages use upstream
JavaScript MCP components for framing, correlation, and negotiation. A2A projects protocol content,
builds agent cards, checks endpoints, and reduces streamed task results in Rust. The default
v1 JSON-RPC send transport uses Rust for envelopes and SSE framing, with JavaScript for fetch
and generated SDK model conversion. Code Mode uses the Core runtime for limit checks, guest
preparation, declarations, and result shaping. QuickJS still evaluates guest code in a Node worker.
Sandbox policy, path handling, fence decisions and command classification run in Rust. The
sandbox-node package continues to run the platform isolation mechanisms. Responses, Chat
Completions, Anthropic Messages and Gemini Interactions
serialize requests and translate SSE frames in Rust. Their JavaScript facades rehydrate chunks and errors
and manage the async iterators. The embedding engine plans the batches, keeps
the order, retries and decides from facts about texts and vectors. The host reads the arrays of a provider once.
The public vectors retain their original JavaScript values and precision.
[Embedding engine](../rust/core/src/embedding/engine.rs) · [Embedding binding](../packages/core/src/composition/embedding/call-loop.ts)
[Responses translator](../rust/core/src/wire/responses/translate.rs) · [MCP runtime](../packages/mcp/src/client/runtime-helpers.ts)

The baseline and migrated Next.js Edge full-agent probe both encountered an unavailable
`AbortSignal.any`. Browser and workerd tests exercise full streaming and abort propagation.
[Next.js probe and compatibility decision](rust-next-edge.md) · [Runtime and benchmark results](rust-baseline.md)
