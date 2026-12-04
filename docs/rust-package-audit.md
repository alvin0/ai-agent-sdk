# Rust ownership across SDK packages

This source audit covers the 32 manifests under `packages/*` and their 52 public JavaScript entry
points, alongside the corresponding type and package metadata exports. Runtime labels come from
each manifest’s `aiAgentSdk.runtime`. The release matrix tracks the platform-specific native carriers
under `rust/npm`. Rust-backed denotes direct dispatch to the shared crate from a package’s own
entry points. Eight packages and 19 public entry points load private Rust bindings directly.
Other packages can reach Rust through Core or a wire codec. Host integrations invoke existing
runtime or third-party APIs. A re-export exposes
another package’s implementation under an existing public import. The remaining policy column
records TypeScript ownership over host operations and portable decisions. The separate package
compatibility checks cover emitted runtime exports and declarations.
[Rust modules](../rust/core/src/lib.rs) · [Distribution and runtime selection](rust-core.md)

## Shared core and wire packages

| Package | Runtime and ownership | Remaining portable TypeScript policy or mapping |
| --- | --- | --- |
| `core` | Universal, Rust-backed orchestration, scheduling, accounting, history, and selected capability policies. Rust evaluates eligible detached output-schema trees. [Core exports](../packages/core/src/index.ts) · [Captured schema tree](../packages/core/src/agent/tool/output-schema-tree.ts) · [Rust modules](../rust/core/src/lib.rs) | JavaScript supplies SDK objects and host operations. Dynamic or ineligible schema trees keep the live traversal and canonical equality checks. [Output schema](../packages/core/src/agent/tool/output-schema.ts) |
| `protocol-anthropic-messages` | Universal, Rust-backed block state, completion state, request grouping, cache placement, and thinking budget decisions. [Stream state](../packages/protocol-anthropic-messages/src/stream-state.ts) · [Request grouping](../packages/protocol-anthropic-messages/src/serialize.ts#L30) · [Rust](../rust/core/src/wire/anthropic.rs) | JavaScript accumulates usage, maps wire stop codes, converts request blocks, and constructs replay objects using the original text and media. [Usage mapping](../packages/protocol-anthropic-messages/src/stream-usage.ts) · [Request blocks](../packages/protocol-anthropic-messages/src/request-blocks.ts) |
| `protocol-gemini-interactions` | Universal, Rust-backed step and delta classification, stream indices, terminal selection, and multi-record request grouping. [Step routes](../packages/protocol-gemini-interactions/src/open-steps.ts) · [Wire actions](../packages/protocol-gemini-interactions/src/wire-actions.ts) · [Request planner](../packages/protocol-gemini-interactions/src/serialize.ts) | JavaScript owns usage arithmetic, provider error classification, singleton request steps, content parts, and replay objects. The raw Rust replay classifier has no production serializer caller. [Usage and errors](../packages/protocol-gemini-interactions/src/translate.ts) |
| `protocol-openai-chat-completions` | Universal, Rust-backed stream state, completion, request decisions, and reasoning tag processing. [Policy adapter](../packages/protocol-openai-chat-completions/src/chat-policy.ts) · [Reasoning tags](../packages/protocol-openai-chat-completions/src/think-tags.ts) · [Rust](../rust/core/src/wire/chat.rs) | JavaScript assembles text and interleaved tool arguments. It still constructs request items, including tool result flattening and schema fields. [Tool fragments](../packages/protocol-openai-chat-completions/src/translate.ts#L141) · [Serializer](../packages/protocol-openai-chat-completions/src/serialize.ts#L138) |
| `protocol-responses` | Universal, Rust-backed first-seen item state, reasoning labels and source selection, terminal status, replay decisions, and usage arithmetic. [Stream events](../packages/protocol-responses/src/stream-events.ts) · [Replay policy](../packages/protocol-responses/src/replay-policy.ts) · [Rust](../rust/core/src/wire/responses.rs) | JavaScript materializes annotations, opaque native replay, and flattened conversation items. Argument strings remain in the host until emitted. [Stream items](../packages/protocol-responses/src/stream-items.ts) · [Request mapping](../packages/protocol-responses/src/request-messages.ts) |

## Providers and decisions

| Package | Runtime and ownership | Remaining portable TypeScript policy or mapping |
| --- | --- | --- |
| `decision-adapter` | Universal, TypeScript decision runtime with provider callbacks and an HTTP adapter surface. [Runtime](../packages/decision-adapter/src/runtime.ts#L25) · [Exports](../packages/decision-adapter/src/index.ts) | Choice and boolean evidence thresholds, probability and margin gates, and decision result validation are SDK-owned. [Gates](../packages/decision-adapter/src/gates.ts#L25) · [Validation](../packages/decision-adapter/src/validation.ts#L175) |
| `provider-anthropic` | Universal host integration and Anthropic codec re-export. Model and credential bindings compose the HTTP adapter. [Adapter](../packages/provider-anthropic/src/adapter.ts#L175) · [Exports](../packages/provider-anthropic/src/index.ts) | Model defaults, reasoning budget metadata, and cache rejection classification remain provider policy. [Runtime defaults](../packages/provider-anthropic/src/adapter.ts#L286) · [Cache rejection](../packages/provider-anthropic/src/adapter.ts#L368) |
| `provider-antigravity` | Universal host integration with its own TypeScript wire codec. [Adapter](../packages/provider-antigravity/src/adapter.ts#L196) | The request serializer and stream state machine still own item assembly, thought signature replay, and token normalization. [Serialization](../packages/provider-antigravity/src/serialize.ts#L131) · [Stream state](../packages/provider-antigravity/src/translate.ts#L23) |
| `provider-codex` | Universal host integration and Responses codec re-export. [Adapter composition](../packages/provider-codex/src/adapter-build.ts) · [Exports](../packages/provider-codex/src/index.ts) | Catalog modality/model projection and route defaults remain local TypeScript policy. [Catalog](../packages/provider-codex/src/catalog.ts#L23) · [Dialect](../packages/provider-codex/src/adapter-options.ts#L42) |
| `provider-copilot` | Universal host integration using both Rust-backed OpenAI codec packages. [Adapter composition](../packages/provider-copilot/src/adapter-build.ts#L56) | Endpoint selection from overrides and catalog metadata and generation/embedding catalog partition are local deterministic rules. [Endpoint router](../packages/provider-copilot/src/router.ts#L177) · [Catalog partition](../packages/provider-copilot/src/catalog.ts#L143) |
| `provider-gemini` | Universal host integration and Gemini Interactions codec re-export. [Adapter](../packages/provider-gemini/src/adapter.ts#L93) · [Exports](../packages/provider-gemini/src/index.ts) | Embedding decoding maps vectors to request positions and applies profile post-processing. Shared embedding lifecycle remains in core. [Embedding decode](../packages/provider-gemini/src/embedding-support.ts#L151) |
| `provider-http` | Universal Fetch and SSE bridge with `eventsource-parser`, `TextDecoder`, and reader cancellation. [SSE parser](../packages/provider-http/src/stream/parser.ts) · [Manifest](../packages/provider-http/package.json) | SDK HTTP failure classification and status mapping are portable after the host supplies parsed response fields. [Boundary errors](../packages/provider-http/src/common/failure.ts#L96) |
| `provider-openai` | Universal host integration, Responses and Chat Completions re-exports, and separate embedding and decision adapters. [Adapter](../packages/provider-openai/src/adapter.ts#L78) · [Exports](../packages/provider-openai/src/index.ts) | Embedding position validation and decision request/response mapping remain provider-specific TypeScript. [Embedding positions](../packages/provider-openai/src/embedding-response.ts#L127) · [Decision wire](../packages/provider-openai/src/decisions/wire.ts#L7) |
| `provider-typesafe` | Universal host integration using the decision adapter’s HTTP transport. [Adapter](../packages/provider-typesafe/src/adapter.ts#L137) · [Dispatch](../packages/provider-typesafe/src/dispatch.ts) | Typesafe answer-shape normalization and distinction between choice, score, and other response fields. [Decode](../packages/provider-typesafe/src/decode.ts#L7) |

## Transports, credentials, and filesystem integrations

| Package | Runtime and ownership | Remaining portable TypeScript policy or mapping |
| --- | --- | --- |
| `a2a` | Node host integration with Rust stream limits, event reduction and result precedence. JavaScript owns A2A SDK objects, callbacks and disposal. [Rust reducer](../rust/core/src/a2a.rs) [Exports](../packages/a2a/src/index.ts) · [Executor](../packages/a2a/src/server/executor.ts#L49) | The host reads peer message and task fields and constructs the public content and response objects. [Response normalization](../packages/a2a/src/client/content.ts#L32) |
| `auth-node` | Node host integration for environment access, credential files, browser/device login, and HTTP/2. Only source and public package metadata were read. [Environment](../packages/auth-node/src/env.ts#L8) · [File transport](../packages/auth-node/src/common/credential-file.ts#L22) · [HTTP/2](../packages/auth-node/src/http2/fetch.ts#L73) | No standalone cross-runtime policy was identified in the audited credential and transport entry points. |
| `hooks-node` | Node integration for command hooks, HTTP hooks, and settings files. It uses Node child processes and filesystem APIs and accepts a Fetch implementation for HTTP hooks. [Exports](../packages/hooks-node/src/index.ts) · [Commands](../packages/hooks-node/src/command.ts) · [HTTP](../packages/hooks-node/src/http.ts) · [Settings](../packages/hooks-node/src/settings.ts) | Hook output mapping and settings validation run on host-decoded data. [Hook protocol](../packages/hooks-node/src/protocol.ts) · [Settings validation](../packages/hooks-node/src/settings.ts#L212) |
| `instructions-node` | Node host integration for project root, ancestor, and instruction file discovery. [Section](../packages/instructions-node/src/section.ts#L96) · [Discovery](../packages/instructions-node/src/discovery.ts#L49) | Content deduplication and rendering run on already-loaded files. [Rendering](../packages/instructions-node/src/render.ts#L38) |
| `mcp` | Universal MCP SDK client bridge with Rust catalog and reconnect policies and a server compatibility re-export. [Rust policy](../rust/core/src/mcp.rs) [Client entry](../packages/mcp/src/index.ts) · [Server export](../packages/mcp/src/server.ts) · [Connection](../packages/mcp/src/client/connection.ts) | JavaScript retains protocol result mapping, tool object construction and custom filter effects. [Tool selection](../packages/mcp/src/client/runtime-helpers.ts#L44) · [Result mapping](../packages/mcp/src/client/result.ts#L56) |
| `mcp-node` | Node stdio integration reusing the MCP client and re-exporting its error type. [Stdio client](../packages/mcp-node/src/index.ts#L10) | The audited entry points delegate catalog and result policy to `mcp`. |
| `mcp-node-server` | Node stdio and Node request-handler bridge wrapping `mcp-server`. [Entry points](../packages/mcp-node-server/src/index.ts#L37) | The audited entry points delegate tool registration and invocation policy to `mcp-server`. |
| `mcp-server` | Universal host integration using the MCP SDK server, schema validator, and tool callbacks. [Server entry](../packages/mcp-server/src/index.ts) · [Schema adapter](../packages/mcp-server/src/server/input-schema.ts#L10) | Tool result publication and byte/limit decisions remain TypeScript. External JSON Schema interpretation belongs to the selected MCP validator. [Calls](../packages/mcp-server/src/server/advanced-calls.ts) · [Limits](../packages/mcp-server/src/server/advanced-support.ts#L24) |
| `sandbox` | Universal standalone package with Rust authority narrowing, ordered grant intersection and resource breach precedence. [Rust policy](../rust/core/src/sandbox.rs) [Exports](../packages/sandbox/src/index.ts) · [Policy](../packages/sandbox/src/policy.ts#L124) | JavaScript retains approval identity, path normalization, resource sampling and individual access checks. The batched grant planner supplies normalized path keys to Rust for intersection and ancestor comparisons. [Individual access](../packages/sandbox/src/roots.ts#L106) · [Batch planner](../packages/sandbox/src/grant-plan.ts) |
| `sandbox-node` | Node integration for process supervision, filesystem access, and operating system confinement. [Local sandbox](../packages/sandbox-node/src/local.ts#L33) | Parsing and aggregating sampled CPU/resource metadata is separable from collecting a process table. [Supervision](../packages/sandbox-node/src/supervise.ts#L138) |
| `skill-filesystem` | Node host integration for filesystem discovery, bounded reads, YAML parsing, and skill material loading. [Provider](../packages/skill-filesystem/src/provider/filesystem-provider.ts#L17) · [Metadata](../packages/skill-filesystem/src/provider/filesystem-metadata.ts#L64) | Metadata bounds and implicit policy key recognition operate on already-parsed metadata. [Metadata rules](../packages/skill-filesystem/src/provider/filesystem-metadata.ts#L153) |

## Code execution

| Package | Runtime and ownership | Remaining portable TypeScript policy or mapping |
| --- | --- | --- |
| `code-mode` | Universal TypeScript integration that exposes model-written programs as tools. It takes a caller-supplied executor and uses Core’s nested-tool port. [Exports](../packages/code-mode/src/index.ts) · [Tool bridge](../packages/code-mode/src/tool.ts) | Limit validation, source normalization, tool type rendering, and result shaping stay in this package. [Limits](../packages/code-mode/src/tool.ts#L47) · [Normalization](../packages/code-mode/src/normalize.ts) · [Type rendering](../packages/code-mode/src/render-types.ts) · [Results](../packages/code-mode/src/output.ts) |
| `code-mode-quickjs` | Node integration implementing the Code Mode executor with `quickjs-emscripten` and worker threads. The executor locates the guest module and manages worker IPC, deadlines, cancellation, and disposal. [Executor](../packages/code-mode-quickjs/src/index.ts#L168) · [Manifest](../packages/code-mode-quickjs/package.json) | Guest JSON validation and result projection run against QuickJS values inside the guest. Worker lifecycle and bridge replies stay on the Node host. [Guest JSON](../packages/code-mode-quickjs/src/guest-json.mjs) · [Async worker](../packages/code-mode-quickjs/src/worker-async.mjs) · [Sync worker](../packages/code-mode-quickjs/src/worker-sync.mjs) |

## Observability and test support

| Package | Runtime and ownership | Remaining portable TypeScript policy or mapping |
| --- | --- | --- |
| `observability-browser` | Browser IndexedDB host integration. Core owns common exporter admission and queuing. [Runtime plugin](../packages/observability-browser/src/runtime/indexeddb-plugin.ts#L46) | Event identity comparison and duplicate batch consistency are portable validators over records supplied by a transaction. [Storage support](../packages/observability-browser/src/storage/indexeddb-support.ts#L220) |
| `observability-fetch` | Universal Fetch exporter including host abort, delay, and platform `waitUntil`. [Exporter](../packages/observability-fetch/src/fetch-exporter.ts#L18) · [Wait-until adapter](../packages/observability-fetch/src/wait-until.ts) | Retryable status and backoff policy can take explicit clock and jitter inputs. [Fetch transport](../packages/observability-fetch/src/fetch-transport.ts#L9) |
| `observability-node` | Node journal, diagnostics, filesystem transactions, and recovery. [Exports](../packages/observability-node/src/index.ts) · [Runtime recovery](../packages/observability-node/src/journal/runtime-recovery.ts) | Journal frame and acknowledgment shape validation can operate on host-decoded records. [Frame parser](../packages/observability-node/src/journal/runtime-frame.ts#L64) · [Acknowledgments](../packages/observability-node/src/journal/frame.ts#L28) |
| `observability-otel` | Universal host integration for OpenTelemetry API objects and sinks. [Bridge](../packages/observability-otel/src/bridge.ts#L65) | Attribute and metric field projection is deterministic given event data and privacy decisions. [Attributes](../packages/observability-otel/src/bridge-spans.ts#L55) · [Metrics](../packages/observability-otel/src/bridge-metrics.ts#L16) |
| `testkit` | Universal development and conformance harness. [Exports](../packages/testkit/src/index.ts) · [Provider suite](../packages/testkit/src/provider/runner.ts#L42) | Test assertions describe SDK behavior without owning production runtime policy. |

## Installed Responses stream and replay probe

Two temporary npm consumers installed local tarballs with `npm install --offline --ignore-scripts`.
The archived consumer used commit `50bf1500f0144602574e32d6882fc44b44488040`. The candidate
consumer used the staged core and Responses tarballs and their macOS arm64 carrier.
Both used the identical `provider-http` tarball because its source was unchanged. Node 25.6.1
selected the native package by default, the browser facade with `--conditions=browser`, and the
TypeScript compatibility path with `--conditions=edge-light`. The candidate checked the effective
backend of both core and the Responses codec before running.

The probe sent a BOM, an SSE keepalive, CRLF framing, interleaved arguments for two host calls,
reasoning and text deltas, one citation, and a native search replay item through `parseSse` and
`translateResponsesStream`. Each terminal case ran with individual byte reads and repeating
7/2/3/13-byte reads. This split multibyte UTF-8 and SSE delimiters. Tool B closed before tool A.
The completed case retained calls in first-seen order and reconstructed their exact argument
strings. All modes forwarded a late delta for tool B in the raw chunk stream and preserved the
first close in `BlockAssembler`. The incomplete case dropped both host calls at the token cap and
preserved replayable reasoning and native search data. An extra malformed event after either
terminal event was ignored. A malformed event before termination yielded `ModelError` with its
`SyntaxError` cause after an initial valid block start.
[SSE entry point](../packages/provider-http/src/stream/sse.ts#L61) · [Responses translator](../packages/protocol-responses/src/translate.ts#L28) · [Canonical assembly](../packages/core/src/stream/assembler.ts)

Archived TypeScript, Native, WASM, and compatibility transcripts were byte-identical, including raw
chunks, canonical blocks, serialized replay, usage buckets, and malformed-event error fields. Their common SHA-256 was
`855e8b06cf837cb59be68a07c5f1e9d30ec5aa5ffb77d6d3dc7520bb982facd8`. The local fixture and transcripts
are under `/tmp/sdk-package-audit.96T6j2`. This probe exercised the browser WASM entry under Node.
The packed Worker and browser execution results are recorded separately. No provider requests were
made. [Cross-runtime evidence](rust-baseline.md)
