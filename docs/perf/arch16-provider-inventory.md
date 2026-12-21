# Arch16 • Provider, HTTP and MCP ownership

Inventory of `a657bf8b`. The clearest repeated transfer is the repeated reconstruction of an already admitted request. P23 had **201 logical operations and 416 dispatches**. The SDK entered the primary wire encoder once per logical operation but still stringified the HTTP admission 416 times. A reusable Rust request should own its validated limits, endpoint, ordered headers, history projection and encoded body. New attempts still require fresh cancellation, identities, delivery and settlement.

See the [standalone audit](arch16-standalone-audit.md) and [artifact breakdown](arch16-artifact-size.md). No production changes are proposed for this consolidation snapshot.

## Current owners

Paths in this table start in `rust/core/src/`. **G** denotes `js_glue/provider/`. A Rust struct parameterized by JS handles can own sequencing without owning its data. That distinction matters when choosing what can run on a Tokio host.

| Subsystem | Portable Rust state and decisions | Binding or host state still needed today |
|---|---|---|
| Copilot | `provider_copilot.rs:14–95` and `provider_copilot/{routing,config,cache,catalog,exchange,http,oauth}.rs` implement routing, cache transitions, exchange, discovery and OAuth policy. `provider_http/copilot.rs:15–65` holds equal-admission reuse and fixed endpoint resolution for prepared generation. | G `copilot_token_cache.rs:13–86` owns generation and completed entry, but values, in-flight shared promise and application store live across JS handles. G `copilot_adapter.rs:214–238` installs classifier and fetch. G `copilot_store_io.rs:107–165` reads an error stream, redacts it, optionally adds editor guidance and builds a new Response for HTTP to read again. Preserve redaction **before** retaining causes. |
| Codex | `provider_codex/mod.rs:21–48,253`, `endpoint.rs:12–22`, `http.rs:9–29`, auth, refresh, OAuth, usage, catalog and image modules own credential transitions, endpoint and Responses policy. | G `codex_{adapter,store,oauth,http,browser,device,image_tool,media}.rs` hold live store, UI, browser, media and request callbacks. Application storage and browser opening remain host capabilities. |
| OpenAI | `provider_openai/mod.rs:9–159` owns dialect, reasoning and mixed route decisions. `embedding.rs` builds bodies and decodes positions and usage. `wire/chat` and `wire/responses` own projection and incremental translation. | G `generation/{openai,dual}.rs`, `embedding/` and adapter request code retain protocol objects, request transformations, caller context and credential sources. The JS chat packet still selects fields and stores borrowed slots. |
| Anthropic | `provider_anthropic/mod.rs:9–35` selects generation, cache rejection, reasoning and dialect. `wire/anthropic` handles request and Messages stream state. | G `anthropic.rs` and configured transport bind the credential and live translator. JS exposes public iterators and materializes protocol packets. |
| Gemini | `provider_gemini/mod.rs:11–49`, its embedding module and `wire/gemini` own generation, store selection, batch endpoint policy, credential decisions and Interactions translation. | G `generation/gemini.rs` and embedding glue own host handles. Dynamic key lookup, supplied fetch and abort remain observable. |
| Antigravity | `provider_antigravity/mod.rs:21–48` and auth, OAuth, HTTP, provider, request, schema, catalog and stream modules own provider workflow and translation. | G `antigravity{,_auth,_http}.rs` connect auth store, HTTP and iterator callbacks. Account persistence, browser interaction and iterator close depend on the host. |
| Shared HTTP | `provider_http.rs:38–125` and `provider_http/session.rs:86–275` own attempt admission, retained wire body, byte budgets, logs and evidence. `failure.rs:61–124` classifies status, body, request id and delay. `http.rs:113–149` and `provider_http/decode.rs:147–188` own SSE, idle decoding and translator state. | G `configured_connection.rs:13–118,270–335` builds a JS connection even after resolving its fields in Rust. G `adapter.rs:114–218` retains a generation with a live connection and model. G `open/copilot.rs:19–79` reparses admission on changes. G `open/operation.rs` calls fetch and obtains a header packet and reader. Custom protocol, logging and decorated adapters can require the general path. |
| MCP client | `mcp.rs:34–187`, `mcp/{startup,lifecycle,deadline,security,remote_tool,close}.rs` own policy, filtering, generation acceptance and reconnect planning. | `js_glue/mcp/connection.rs:4–78,114–238` installs host state and switches live generations. JS retains MCP client, transport, catalog queue, registry object and tool callbacks. `mcp_stdio_client.rs` and `mcp_stdio_transport.rs` under js_glue require process/stream capabilities. |
| MCP server | `mcp/{server,request_body,projected,result,agent_result}.rs` own request admission, limits and result projection. `tool/registry.rs:50` validates registration batches. | `js_glue/mcp_server/` and `js_glue/mcp_node_server/` connect live transport, server and dispatch objects. Prepared dispatch caches an invocation in JS and still materializes its result before framing. |

Core policies often accept Host effects or a policy callback. That is portable when the host supplies typed values. The current adapters that fetch those facts through the Js trait remain binding-dependent. In particular `provider_http/copilot.rs` is compiled under js-glue and is a starting point for extraction, not a standalone public API.

## JS decisions and host capabilities

Paths below start in `packages/`. Counts are inclusive source spans, including comments, types and adjacent capture code. They locate mixed responsibilities and must not be added as a portable-LOC metric. Generated source is included. Runtime selection, type declarations, constant imports and simple forwarding are omitted.

| File and inclusive lines | Span | Portable work remaining and observable boundary |
|---|---:|---|
| `provider-http/src/configurable/installed.ts:24–57` | 34 | Projection eligibility, scalar checks, defaults, catalog byte measurement, cache and auth shape. Preserve getter and serialization-hook guards. Rust already returns a configuration plan. |
| Same file, 60–103 | 44 | Error packet recognition, deadline selection, model lookup, header order, credential filtering and case normalization, reply assembly. Host must call auth and protocol hooks and join signals. Header values are held in a local array. Two admissions straddle the asynchronous credential effect. |
| `provider-http/src/observation/capture.ts:14–43` | 30 | Admission, correlation checks, start/end pairing, schema, priority and success/error shaping. Port methods, clock, callbacks, error identity and isolated exceptions remain host concerns. |
| `provider-http/src/stream/parser.ts:25–59,68–158` | 35 + 91 | Decoder choice, carry state, EOF and limit handling, activity accounting, packet selection and failure precedence. Reader demand, cancellation, lock release and callback delivery remain host effects. |
| `provider-http/src/stream/packet.ts:3–21`, `stream/idle-deadline.ts:10–51` | 19 + 42 | Packet layout and carry flags, completion/error precedence and iterator lifetime. Rust already decides timeout through idleGuard and closeIdle. JS must run next and return on user iterators. |
| `core/src/internal/rust-host/http-effects.ts:4–43` | 40 | Stream handoff and cleanup choice, repeat header and codec capture, two content-type reads. Keep user fetch, Headers access, thenables and iterator control. Move fixed SDK fields to typed admission. |
| `protocol-openai-chat-completions/src/internal/history-reads.ts:9–119` | 111 | History shape, replay eligibility, content reconstruction, role/source inference, tag selection and expansion. Direct access to arbitrary user messages still needs ordered JS capture. |
| Same package, `src/internal/packet.ts:33–135` | 103 | Slot eligibility, sampling, token cap, stop, tools and native-tool handling, tool schema borrowing, packet fallback and identity cache. The baseline spreads parameters, including extra enumerable getters. Keep the captured values even when unused by the codec. |
| Same package, `src/internal/slot-output.ts:6–37`, `src/serialize.ts:8–45`, `src/translate.ts:47–75` | 32 + 38 + 29 | Slot splicing, JSON fallback, selection of byte, packet or event stream. Preserve object aliasing on the public object API, exact fetch body bytes, iterator close and native errors. |
| `protocol-responses/src/serialize.ts:8–44`, `protocol-anthropic-messages/src/serialize.ts:9–34`, `protocol-gemini-interactions/src/serialize.ts:7–32` | 37 + 26 + 26 | Request field selection, encoded-history eligibility and string splicing. The corresponding `internal/json.ts:6–30` files handle bytes and JS error reconstruction. Preserve toJSON and original SyntaxError where exposed. |
| `protocol-openai-chat-completions/src/errors.ts:115–170` | 56 | Origin fallback, transport error facts and conversion to public errors. Rust decides error codes. JS preserves the caller’s error identity and reads the clock, URL and date primitives. |
| `core/src/composition/embedding/input-transport.ts:11–36`, `planner-host.ts:42–48`, `call-driver.ts:36–235` | 26 + 7 + 200 | Input tags, text normalization, batch emission, defaults, cache coordination and result assembly. Rust owns fault admission and planner decisions. JS must retain ordered iterator reads and close hooks, user cache calls, abort, provider callbacks and promise identity. |
| `provider-copilot/src/option-reads.ts:3–34` | 32 | Optional field selection and renaming are mixed with required repeated getter reads. Keep the latter at capture. Family adapters for Codex, Gemini, Anthropic and OpenAI mainly forward to Rust, check installed capabilities or materialize public classes. Antigravity `src/translate.ts:11–18` owns JS iterator completion and return. |
| `mcp/src/client/catalog-policy.ts:6–27`, `client/registry-batch.ts:8–15,25–46,58–70` | 22 + 8 + 22 + 13 | Name interning and word layout, registry fallback, descriptor eligibility, metadata capture and callback binding. Rust chooses allowed indices. JS must retain callback identity and honor custom registries. |
| `mcp/src/client/transport-effects.ts:7–49` | 43 | Client queue and cleanup sequencing around promise, timer, signal and MCP-client calls. The transport and listener removal are genuine host work. |
| `mcp-server/src/server/prepared-tool.ts:28–73,75–95,99–143` | 46 + 21 + 45 | Configuration matching and dispatch selection, block filtering and additional-context merge, limits, timeout validation, id construction and result shaping. Retain dispatch callbacks, error objects, abort delivery and framework responses. |
| `mcp-server/src/common/preferred-state.ts:21–36` | 16 | Factory symbol and identity map live on the host. Policy is delegated to Rust. `mcp-node` and `mcp-node-server` additionally require subprocess, stream and HTTP server objects. |

The persistent JS surface also includes Proxy traps, property descriptors, object identity, custom credential stores, clock/entropy providers, user-supplied AbortSignals and Promises, logging and observer callbacks. Standard fetch can be a Rust transport for a standalone host. A custom fetch, a browser reader or an exposed Response cannot be silently replaced by reqwest.

## Request transfer ledger

The counters below cover the accepted b35 release artifacts. I reused the archived P23 and P41 operation traces and expanded their existing offline probes with count-only instrumentation to separate callers. I replayed P1 origin with the same instrument because its archived Vitest report gave durations only. There was no build, live request, timing or memory experiment. These are **WASM** calls. They describe the pre-merge artifacts identified in the [size report](arch16-artifact-size.md), not a rebuilt a657bf8b.

* P23 (`tests/unit/copilot-adapter-headers.spec.ts:715–765`) has 100 seeds, 201 prepares and 201 drains. The drains contain 416 attempts including 215 retries. Both columns divide by 201. The dispatch loop includes retries and excludes prepare. Summing the two gives 4,823.4 imported calls per logical operation. The original per-seed figures were 3,551.55 and 6,143.50, **different denominators**.
* P41 message (`tests/unit/copilot-cross-provider-errors.spec.ts`) excludes two editor signatures, leaving 98 pairs. Both adapters see the same scenario. Reference and Copilot are separate operations. Their import totals 172,227 and 292,227 sum to the archived 464,454. Do not attribute the reference traffic to Copilot.
* P1 here means the Copilot origin property (`tests/unit/copilot-adapter-headers.spec.ts:426–467`). Each of 100 seeds constructs an adapter, generates twice in mixed order and lists once. The generation and list columns divide by 200 and 100 respectively. Cold exchange work is amortized across those two generations. Cleartext rejection is a separate test.
* Construction sits outside these columns. Imports per setup were 1,031.72 for P23, plus 61.27 for withRetry, 755.34 averaged across P41 adapters and 1,031.71 for P1. The P1 **agent runner** is a different workload. Its archived b24 agent-stream-3x4 run had 73 entries / 390 tracked JS ops native and 75 / 439 WASM per workload (`progress-wire.md:10733–10738`).
* Historical native Linux uprobes counted 11,989.5 selected N-API calls per P23 seed and 11,500.2 per P41 **parity** seed in b33 (`progress-wire.md:12527–12531`). Those include construction, predate native key caching and use another P41 case. No matched b35 native per-site trace was available for these three windows. I have not converted WASM calls into native estimates.

### Where values change owners

| Transfer | Observed frequency and contract | Ownership needed to retire the repeat |
|---|---|---|
| JS adapter → Rust preparation → JS connection/model | 201 httpAdapterPrepare, 201 capabilityOperation and 201 catalogPacket in P23 prepare. P41 and P1 use implicit prepare. Each generation resolves catalog metadata once. Plain snapshot and materialization show up in the core/errors bundle. | Retain a versioned immutable catalog and typed configuration in the provider instance. Resolve a generation against that revision. Publish the public model once. Still evaluate user overrides and live stores at their baseline read points. |
| Credential, auth and header layers | P23 prepares invoked providerHttp and runOwned 100 times each for the exchange path. P41 Copilot made two direct provider-http JSON encodes and one decode per operation. The configured fast path sends public names then credential facts, retaining actual strings in JS. | Keep the exchange ticket, freshness, route and resolved header layers with the Rust provider. Request only a credential callback or refresh when required. Retain per-operation scope, clear on rotation, and never use a process-global user cache. |
| Message and protocol inputs | P23 dispatch made 402 messageLeaf calls, 94 chatSlots and 107 responsesSerialize. Chat produced 476 direct stringifies and 194 parses, including 194 endpointPath calls. Responses made 214 stringifies for request and dialect. | Own history projection, schema versions, route, dialect and endpoint in Rust. Keep request and body in the same prepared call. Avoid a second binding for a built-in codec where available. Keep the public request object and custom translator paths observable. |
| HTTP admission | `core/src/internal/rust-host/http-effects.ts:25–33` stringifies display, provider, model, header entries, sensitive names, idle, codec and capability facts. P23 had 416 such calls for 201 bodies. Each P41 and P1 generation had one. Rust compares the packet in `provider_http/copilot.rs:33–51` after capture. | An immutable prepared request can retain Rust bounds, endpoint and encoded body and lease them to each dispatch. Only re-admit values that are live by contract. No reuse across mutated user data, credential rotation or simultaneous readers. |
| Attempt and retry | P23 had 201 modelAttemptStream entries and 215 additional providerHttp and runOwned entries in the dispatch window. There were 430 hostHelpers calls. These entries include failure handling and do not count network requests. | Own retry budget, delay decision, evidence and terminal accounting in the operation. Use a direct host timer for real waits and ordered receipts for callbacks. Do not share a signal, observer span or teardown across attempts. |
| Network and SSE | One fetch per dispatch plus authentication traffic. JS supplies status, selected header reads and reader demand. `captureHttpHeaders` deliberately reads content-type twice. P23 dispatch used 8.741 U8 conversion helpers per logical operation, including non-network data. | Keep one status/header snapshot after observable reads, the decoder, pending bytes, usage and finish state in Rust. Retain Fetch plus cancellation in browser hosts. Pass backpressure and one bounded chunk batch at a time. Avoid building JS events unless subscribed. |
| Errors, causes and observations | P41 Copilot called hostHelpers twice, observationPolicy twice and callHost once per operation. Its error body can cross into a redacted Response and back into the HTTP reader. `js_glue/provider/errors.rs` recovers causes, and `http_surface_data.rs` probes a failure before the public constructor. | Own the sanitized body, parsed detail, selected request id, status, retry delay and envelope in Rust. Preserve public cause chain and thrown identity, including hostile descriptors. Deliver an ordered observer record only at handoff. Reuse a single validated envelope internally. |
| MCP catalog and calls | No MCP traffic in the three provider fixtures. Historical b24 cold /12 was 25 entries / 111 tracked ops native and 25 / 139 WASM per workload (`progress-wire.md:10926`). Catalog uses word ids and an optional schema packet. On the successful prepared server path, input framing and rawArguments serialize input twice. Output framing and projection serialize result and captured fields separately. Two frame responses and one projection are parsed (`prepared-tool.ts:106–139`). | Bind Rust catalog version, schema and callback id together. Own call ids, byte limits, result blocks and lifecycle until delivery. Keep two observed input serializations for getter/toJSON-bearing inputs. A Rust-origin value can retain typed data and one validated byte representation. Measure MCP separately before choosing a redesign. |

### Counter definitions and coverage

The scratch Node loader selected the core and protocol Edge artifacts, wrapped each imported function at WebAssembly instantiation, and counted only during the specified unmodified assertion bodies. It skipped unrelated A2A/MCP test setup. P23 and combined P41 reproduced **every normalized import count** in b35. Extra counters recorded direct JSON calls in loaded SDK dist JS, generated conversion helper entries and direct wasm export call statements. Only names and counts were retained. No request, credentials or argument values were logged.

These tables overlap. For example, JSON.parse in an imported shim is an import, and may use getStringFromWasm0. A closure can itself cause more imports. Conversion helper counts include non-JSON text and views. Direct bundle calls exclude indirect or aliased JSON calls and JS engine internals. The binding subset excludes internal helpers and closure trampolines. It counts emitted call statements, not every indirect invocation through a function pointer. The generic import is opaque. Rust-internal serde passes have no boundary event and are not observable in this trace. Counts cannot establish bytes, allocation cost or a physical latency floor. Dashes mean no observed calls. Values below are per operation, rounded to three decimals.

#### Direct JSON calls in the SDK JS bundles

| Site | P23 prepare | P23 dispatch loop | P41 reference | P41 Copilot | P1 generate | P1 list |
|---|---:|---:|---:|---:|---:|---:|
| `protocol-openai-chat-completions/index.js.stringify` | — | 2.368 | — | 2.000 | 2.000 | — |
| `core/errors.js.stringify` | 1.000 | 1.070 | 1.000 | 1.000 | 1.000 | — |
| `core/model-stream.js.stringify` | — | 2.070 | 1.000 | 1.000 | 1.000 | — |
| `protocol-responses/index.js.stringify` | — | 1.065 | 2.000 | 1.000 | 1.000 | — |
| `core/errors.js.parse` | 1.000 | — | 1.000 | 1.000 | 1.000 | — |
| `protocol-openai-chat-completions/index.js.parse` | — | 0.965 | — | 0.500 | 0.500 | — |
| `provider-http/index.js.stringify` | — | — | — | 2.000 | — | — |
| `provider-http/index.js.parse` | — | — | — | 1.000 | — | — |

#### Conversion helpers in generated WASM glue

| Site | P23 prepare | P23 dispatch loop | P41 reference | P41 Copilot | P1 generate | P1 list |
|---|---:|---:|---:|---:|---:|---:|
| `getStringFromWasm0` | 64.393 | 112.766 | 81.622 | 138.643 | 100.340 | 37.050 |
| `passStringToWasm0` | 45.458 | 59.980 | 60.184 | 97.816 | 72.405 | 33.000 |
| `getArrayU8FromWasm0` | 1.995 | 8.741 | 2.847 | 3.694 | 7.500 | 1.000 |
| `getArrayJsValueViewFromWasm0` | — | 2.070 | 1.000 | 1.000 | 1.000 | — |

#### Calls back into WASM from generated glue

| Site | P23 prepare | P23 dispatch loop | P41 reference | P41 Copilot | P1 generate | P1 list |
|---|---:|---:|---:|---:|---:|---:|
| `__externref_table_dealloc` | 41.398 | 131.075 | 37.500 | 102.745 | 93.005 | 22.000 |
| `closure invocations` | 37.896 | 124.866 | 29.500 | 82.735 | 87.500 | 19.000 |
| `Binding subset` | 7.000 | 10.244 | 11.000 | 29.510 | 11.505 | 5.000 |
| `coreJsGlue` | 2.005 | 5.139 | 5.000 | 11.010 | 3.005 | 1.000 |
| `__wbindgen_free` | 3.000 | 2.965 | 3.000 | 7.500 | 5.500 | 2.000 |
| `randomDraw` | 2.000 | 1.000 | 1.000 | 3.000 | 3.000 | 2.000 |
| `providerHttpJsBridge` | 1.000 | — | 3.000 | 5.000 | 2.000 | 2.000 |
| `__wbindgen_destroy_closure` | 0.498 | 3.139 | 1.000 | 3.000 | 1.500 | — |
| `rusttask_runOwned` | 0.498 | 1.070 | — | 2.000 | 0.500 | — |
| `catalogPacket` | 1.000 | — | 1.000 | 1.000 | 1.000 | — |
| `providerHttp` | 0.498 | 1.070 | — | 1.000 | 0.500 | — |
| `responsesSerialize` | — | 0.532 | 1.000 | 0.500 | 0.500 | — |
| `chatOperation` | — | 0.965 | — | 0.500 | 0.500 | — |
| `chatSlots` | — | 0.468 | — | 0.500 | 0.500 | — |
| `observationPolicy` | — | — | — | 2.000 | — | — |
| `sdkJsGlue` | — | — | — | 2.000 | — | — |
| `callHost` | — | — | — | 1.000 | — | — |

#### WASM imports by normalized name

| Site | P23 prepare | P23 dispatch loop | P41 reference | P41 Copilot | P1 generate | P1 list |
|---|---:|---:|---:|---:|---:|---:|
| `All imports` | 1766.940 | 3056.468 | 1757.418 | 2981.908 | 2945.345 | 960.050 |
| `read_key` | 431.070 | 725.891 | 378.888 | 697.194 | 750.615 | 235.000 |
| `__wbindgen_is_undefined` | 241.537 | 453.517 | 278.327 | 402.102 | 420.850 | 130.000 |
| `call` | 161.139 | 293.279 | 127.276 | 272.122 | 293.000 | 85.000 |
| `__wbindgen_is_null` | 125.721 | 236.547 | 134.214 | 231.990 | 213.900 | 59.000 |
| `__wbindgen_generic` | 127.259 | 244.776 | 112.918 | 245.235 | 203.875 | 62.050 |
| `set` | 154.662 | 167.358 | 107.194 | 200.173 | 209.810 | 77.000 |
| `new` | 62.353 | 106.174 | 58.255 | 111.245 | 105.115 | 26.000 |
| `__wbindgen_number_get` | 42.448 | 140.209 | 60.673 | 84.980 | 98.600 | 27.000 |
| `__wbindgen_is_object` | 46.433 | 84.577 | 77.020 | 98.867 | 67.900 | 31.000 |
| `__wbindgen_is_function` | 38.448 | 59.010 | 52.173 | 78.173 | 55.100 | 26.000 |
| `__wbindgen_string_get` | 37.955 | 48.373 | 47.184 | 63.306 | 58.400 | 28.000 |
| `read_index` | 42.433 | 43.179 | 35.398 | 79.398 | 56.000 | 25.000 |
| `__wbindgen_jsval_eq` | 26.448 | 70.373 | 33.000 | 47.082 | 45.100 | 15.000 |
| `push` | 35.418 | 44.721 | 37.000 | 56.000 | 49.750 | 17.000 |
| `__wbindgen_is_falsy` | 20.423 | 65.950 | 17.929 | 44.776 | 47.500 | 7.000 |
| `__wbindgen_boolean_get` | 21.488 | 26.244 | 39.173 | 47.173 | 26.100 | 18.000 |
| `length` | 19.468 | 31.502 | 18.541 | 21.082 | 37.000 | 16.000 |
| `__wbindgen_is_string` | 17.488 | 19.826 | 31.827 | 34.827 | 22.100 | 14.000 |
| `get` | 27.453 | 12.697 | 14.235 | 19.235 | 27.500 | 24.000 |
| `queueMicrotask` | 6.468 | 39.716 | 7.806 | 18.194 | 28.000 | — |
| `construct` | 5.990 | 32.682 | 13.020 | 24.010 | 21.815 | 1.000 |
| `bind` | 8.493 | 21.766 | 12.000 | 17.010 | 15.505 | 5.000 |
| `parse` | 10.478 | 17.408 | 7.000 | 17.000 | 18.000 | 7.000 |
| `resolve` | 15.960 | 9.557 | 4.000 | 21.694 | 16.000 | 7.000 |
| `has` | 5.990 | 19.254 | 20.235 | 18.235 | 6.000 | 4.000 |
| `stringify` | 7.478 | 8.060 | 8.418 | 11.418 | 10.300 | 3.000 |
| `freeze` | 11.965 | 1.781 | 4.000 | 4.000 | 11.000 | 3.000 |
| `getOwnPropertyDescriptor` | 5.493 | 5.139 | 6.000 | 3.000 | 8.500 | 4.000 |
| `instanceof_Uint8Array` | 1.995 | 8.741 | 2.847 | 3.694 | 7.500 | 1.000 |
| `prototypesetcall` | 1.995 | 8.741 | 2.847 | 3.694 | 7.500 | 1.000 |
| `isArray` | 3.990 | 2.139 | 6.000 | 1.000 | 4.000 | 2.000 |
| `_wbg_cb_unref` | 0.498 | 3.139 | 1.000 | 3.000 | 1.500 | — |
| `apply` | — | 2.070 | 1.000 | 1.000 | 1.000 | — |
| `asyncIterator` | — | 2.070 | — | — | — | — |
| `hasInstance` | 0.498 | — | — | — | 0.500 | — |
| `static_accessor_PROMISE` | 0.005 | — | 0.010 | — | 0.005 | — |
| `static_accessor_JSON` | 0.005 | — | — | — | 0.005 | — |
| `static_accessor_SYMBOL` | — | — | 0.010 | — | — | — |

## Arch16 release baseline

Revision `2325a413` against TS `65bdc1d`, Node 24.13.0 on Linux x64. See the [runtime matrix](arch16-runtime-matrix.md) for release artifact preparation. The functional preflight removed timing and memory probes. It retained the property assertions and compared all returned MCP outputs across the three lanes and against the in-memory peer.

| Offline case | Unit per lane | TS | Native | WASM |
|---|---|---|---|---|
| Copilot P51 dispatch | 110 seeds | Pass | Pass | Pass |
| Copilot P51 ledger | 100 seeds | Pass | Pass | Pass |
| Copilot P23 | 100 seeds | Pass | Pass | Pass |
| Copilot P1 origin | 100 seeds | Pass | Pass | Pass |
| Copilot P1 cleartext | 100 seeds | Pass | Pass | Pass |
| MCP 12, cold and warm | Refresh and 3 calls each | Pass | Pass | Pass |
| MCP 160, cold and warm | Refresh and 40 calls each | Pass | Pass | Pass |

Cases are from `tests/unit/copilot-attempts.spec.ts`, `tests/unit/copilot-adapter-headers.spec.ts` and `scripts/perf/p3-boundary-ab.mts`. A scratch driver used the same assertions and dist entry points in each lane. The five properties executed 510 seeds per lane. MCP verified names, three or forty replies, and one catalog revision increment. These results cover behavior only.

**Paired performance baseline pending.** No quiet grant arrived during the wire lane’s first request (09:51–10:23 local time on 18 December). The lane released the request slot for the runtime lane. Wall time, calling-thread CPU, RSS, JS heap, WASM linear memory and bootstrap intervals remain unmeasured for this revision. Earlier wire batches used different core builds and cannot fill these cells. There is no regression verdict from this preflight.

The prepared protocol rotates case order, uses ten paired rounds with five comparisons in each direction and takes the median of round ratios with a 90% paired bootstrap interval. Each lane starts a new process per group. Provider windows include the complete seeded test body. MCP uses the P3 in-memory peer, five warmups and 15 measured refresh-plus-call samples per case and round. Cold setup and teardown stay outside the window. Collect wall time with `performance.now()`, CPU with `process.threadCpuUsage()` and before/after `process.memoryUsage()` RSS and heapUsed. Sum the installed WASM modules’ exported memory buffer lengths separately. These are endpoint measurements, not peak allocation estimates.
