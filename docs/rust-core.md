# Rust core and JavaScript hosts

The SDK keeps its TypeScript package entry points. The portable Rust crate supplies turn sequencing,
model and tool decisions, memory policies and stream processing. Both bindings call that crate in
process. A Rust application can depend directly on the crate and supply its own host.
[Shared core](../rust/core/src/lib.rs) · [JavaScript entry points](../packages/core/package.json)

## Ownership in a turn

The host starts one `TurnDriver` per turn. Rust requests an operation such as reading a model
round, dispatching tools, or running the completion hook. JavaScript awaits the original callback
or iterator, applies the result, and returns feedback. Rust validates the transition and selects the
next operation. A rejected transition leaves the driver in its preceding state. The host keeps
exceptions, messages, tool results, and plugin instances in their original JavaScript representation.
[Turn driver](../rust/core/src/execution.rs) · [Host adapter](../packages/core/src/agent/loop/turn/rust-lifecycle.ts)

| Area | Shared decisions and state | Host responsibilities |
| --- | --- | --- |
| Agent execution | Turn phases, continuation, yield, round disposition, tool and token budget reminders, exhaustion, finalization, deep-mode completion, draft replay and submission admission | Provider calls, hooks, history writes, teardown and event delivery |
| Tools, skills and permission | Segment scheduling, budget tickets, repeat detection, approval, skill catalog admission, evidence selection and captured output-schema decisions | Concurrent JS promises, interceptors, approval broker, tool bodies, schema property access and result identity |
| Stream and usage | Terminal ordering, event/byte limits, wire block lifecycle, block projection, normalized counters, usage requirements and run ledger delivery policy | Async iterators, event serialization, estimator callbacks, error construction and assembly state tied to block objects |
| Memory and history | Admission by capacity, generated ID sequence, pinned memory priority and truncation, compaction budgets and pressure cooldown, unanswered input selection, and allocation of the image retention budget | Snapshots, locale comparisons, string escaping, JS messages, storage adapters, clocks and placeholder callbacks |
| Agent collaboration | Mailbox reservations, wake coalescing and acknowledgment, dependency release, queued spawn order, task and progress transitions, batch completion and write-scope conflicts | Transport clients, worker instances, timers, immutable records and callbacks |
| Model failover and retries | Ready-member order, cooldown generations, stale-success handling, model limit precedence, retry admission, reasoning-prefix commitment and replay, backoff and attempt usage attribution | Provider instances, async iterator cleanup, clocks, random source, observers, original chunks and provider errors |
| Embedding batches | Item, token and byte limits, singleton overflow, dispatch order, cancellation, first-failure selection, usage coverage and ordered counter aggregation | Input iterators, concurrent promises, estimator callbacks, provider getters, warnings and returned vector objects |
| Composition lifecycle | Lease admission, seal, settlement, and close quiescence | Abort signals, deadlines, resources, observers and promise settlement |
| Model catalog and registry | Static, fresh and stale catalog selection, backoff, revisions, live route ordering and configured model selection | Frozen catalog snapshots, provider objects and callbacks, shared promises and per-waiter cancellation |
| Observation delivery | Capacity and priority eviction, protected usage, batch sizes, best-effort delivery under pressure, partial acknowledgment and retry decisions | Event identities, exporter responses, clocks and callbacks |
| Provider wire protocols | Stream and block transitions, replay and request-shaping decisions for Responses, Chat Completions, Anthropic Messages and Gemini Interactions | Provider objects, JSON and SSE parsing, JavaScript property access, payload and exception identity |
| Trace and observation privacy | Parent and end-event lookup in stream order, key classification, and usage rollups | Event getters, date parsing, payloads, redaction and byte measurement |

The JavaScript layer waits for consumer demand and routes the run's abort signal through model and
tool execution. Dropping a turn's host stack releases its per-turn binding handles. Strings whose
code-unit identity matters use UTF-16 across the boundary. Bulk operations pass numeric metadata
and use indexes to select values from the host's existing objects.
[Tool admission](../packages/core/src/agent/loop/admission.ts) · [Binding contracts](../packages/core/src/internal/rust-runtime/index.ts)

The assembler updates closure permission with the original JavaScript block, preserving the
payload getter order and reentrant close behavior. Shared Rust owns turn stream admission and
block projection. The Native and WASM bindings retain the raw block closure ledger for ABI
compatibility. The core and wire packages use TypeScript for persistent handles when WASM
finalizers are unavailable. Stateless calls can still use Rust.
[Raw block closure ledger](../rust/core/src/protocol/assembly.rs) · [Block assembler](../packages/core/src/stream/assembler.ts)

Gemini Interactions keeps a single host map from provider keys to open JavaScript step objects.
Rust still allocates SDK indices, determines the finish reason and classifies wire deltas. The
codec caches up to two recognized actions per step kind and binding instance.
[Gemini open steps](../packages/protocol-gemini-interactions/src/open-steps.ts) · [Delta classification](../packages/protocol-gemini-interactions/src/wire-actions.ts)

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

The four protocol packages, A2A, MCP and sandbox each install a private runtime. Its public entry points work with
the original 0.1.19 core peer as well as the migrated core. Node and Bun share the SDK's native
carrier. Each universal package uses its own feature-specific WASM in browser and workerd builds. A2A ships an embedded Node fallback. Sandbox can be installed without Core. The core WASM build contains the SDK runtime without any of the optional protocols.
[Protocol features](../rust/wasm/Cargo.toml) · [Cross-version packed checks](../scripts/test-packed-protocol.mts)

## Distribution and runtime selection

| Consumer | Entry selected by package exports |
| --- | --- |
| Node and Bun | A Node-API addon in an exact-version optional npm package for the host OS, CPU and Linux libc. If the addon is unavailable, a host supporting synchronous ESM loading can initialize the embedded WASM. Hosts without that facility use the TypeScript compatibility path. |
| Cloudflare Workers | The `workerd` condition imports a compiled WebAssembly module as an asset and passes it to wasm-bindgen's synchronous initializer. |
| Browser, Deno and generic ESM | The web facade instantiates embedded WASM when the host permits compilation. A restrictive CSP or unavailable WebAssembly uses the TypeScript compatibility path. |
| Next.js Edge | The `edge-light` condition uses the existing universal TypeScript implementation. It can run in isolates that prohibit dynamic WASM compilation. |
| Rust | Add a path dependency on `rust/core`. Use `host::run_turn` with an async host callback, or use `execution::TurnDriver` to integrate with a host-owned event loop. |

Each Node entry checks the addon's ABI revision for its own package before installing it.
A carrier built without a particular codec can still serve Core and its other codecs. The
missing codec follows its normal fallback path. Node loads the embedded WASM on demand
through a literal CommonJS import that bundlers can relocate with the application.
[Node loader](../scripts/rust-build/loaders/node.mjs) · [Native ABI](../rust/native/src/lib.rs)

Core requires revision 6 for the current private bindings.
Responses, Chat Completions and Gemini require revision 2. An older same-version carrier
can expose the Chat planner and still fail when the host hides the global `process` object.
The revision check selects the embedded WASM in that case. Anthropic, A2A, MCP and sandbox
use revision 1. Each package negotiates independently in a mixed installation.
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
Its existing public TypeScript declarations stay in the SDK packages. CI compares them to the
archived SDK and type-checks the generated WASM interfaces against the private binding contracts.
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

`WASM_BINDGEN` can point to a verified CLI executable. The build checks its version. A plain
TypeScript development build also runs without prepared Rust artifacts and exercises the compatibility
implementation. For release verification, exercise the packed binaries explicitly.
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

MCP and A2A use the existing upstream client and server implementations through JavaScript. Sandbox
packages use their existing isolation mechanisms. Provider translators keep payloads in their
original JavaScript representation while Rust selects operations on those payloads. For example,
the Responses codec keeps the host's reasoning and tool payloads intact while Rust tracks their
item indices, paragraph boundaries and terminal recovery. For embeddings, the host reads provider arrays and proxies in their original order. Rust validates numerical result-shape facts.
[Responses translator](../packages/protocol-responses/src/translate.ts) · [MCP runtime](../packages/mcp/src/client/runtime-helpers.ts)

The baseline and migrated Next.js Edge full-agent probe both encountered an unavailable
`AbortSignal.any`. Browser and workerd tests exercise full streaming and abort propagation.
[Next.js probe and compatibility decision](rust-next-edge.md) · [Runtime and benchmark results](rust-baseline.md)
