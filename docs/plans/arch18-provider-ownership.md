# Arch18 provider ownership and Arch19 transport

Design proposal against `e433736b`. Start with Copilot using the built-in Chat and Responses codecs. Keep Fetch as the default on every JS runtime. First remove repeated construction and admission work on that path. Evaluate native HTTP independently so swapping network stacks cannot mask a binding regression.

## Construction cost and ownership

[Arch17 setup](../perf/arch17-setup-profile.md) isolated fresh P23 inputs on `4f6ac96f`. These are median µs, excluding retry wrapping, credential exchange, prepare and dispatch.

| Construction | TS | Native | WASM | Excess native / WASM |
|---|---:|---:|---:|---:|
| Counting store | 11.63 | 66.09 | 84.30 | 54.46 / 72.67 |
| Copilot adapter | 86.86 | 300.90 | 390.59 | 214.04 / 303.73 |
| Combined, measured separately | 98.95 | 368.71 | 477.30 | 269.75 / 378.35 |

The adapter takes 3.46× and 4.50× TS and accounts for about 80% of the excess. Native adapter samples attribute 33.1% to N-API and 21.8% to binding code. Of 1,610 samples, 155 have nearest N-API site call_function and 91 get_property. WASM attributes 36.3% to imports and 44.4% to compiled code, with 186 key reads, 127 sets and 78 calls. The Rust builder repeatedly constructs JS records and invokes factories on them. TS accesses these records locally. These categories explain where to intervene, not the savings achievable by removing any one function. The counting wrapper is user code and must still see every store call.

Current sequence, with Rust paths relative to `rust/core/src/js_glue/provider/` and TS paths relative to `packages/`:

| Source | Actual lifetime and work |
|---|---|
| `memory_credentials.rs:4–41` | Separate store construction clones initial data, stores file, revision and hooks in JS, binds read and commit, then defines the credential store. A single store can outlive or serve several adapters. |
| `copilot_surface.rs:8–18`, `credential_store.rs:4–94,117–175` | Read authStore, admit descriptors, metadata and methods, capture receiver and supply the store to build. Preserve legacy forms and validation at this point. |
| `copilot_adapter.rs:119–169`, `provider-copilot/src/option-reads.ts:3–13` | Capture endpoint overrides and extra prefixes, optionally collect a router, resolve editor headers, create the live secrets object, validate catalog bounds and read id and tokenCache. Only the default cache builds exchange options and local cache state. |
| `copilot_adapter.rs:22–68,269ff` | Read dialect promptCacheKey or draw a session id, capture endpoint observer and origin options, spread dialect and set key. Construct auth resolver with store, cache, secrets, editor and a shared direct-install flag. |
| `copilot_adapter.rs:77–108,171–199,241–261` | Fixed models without overrides or observer can share static dual protocol methods. Otherwise build router and dual protocol, and bind discovery for nonfixed models. Discovery reads fetch later and learns the catalog. |
| `copilot_adapter.rs:201–239`, `provider-copilot/src/option-reads.ts:14–35` | Copy optional limits, defaults, retry and logger fields via a JS object and entries into a Rust map of JS values. Add base headers, cached classifier and fetch wrapper with redaction state. |
| `copilot_install.rs:25–62`, `provider-http/src/configurable/runtime-provider.ts:24–26` | Build another full JS source record, call the HTTP factory, re-enter Rust. A scoped identity slot already lets the same runtime take admitted fields once. Custom loggers and separate package runtimes need the ordinary complete input. |
| `provider-copilot/src/adapter-build.ts:17–25` | Chat factory, Responses import, frozen transport headers and hook table already have module lifetime. Do not count them as fresh adapters. |

### Replace the private factory round trip

One synchronous binding `createCopilot(options, capabilities) -> ProviderHandle` captures directly into a builder. The binding owns the one construction call. Host reads inside it remain observable. No speculative prewalk, generic snapshot of options, command list or read replay. Keep the SDK's existing public factory, property descriptors, method extraction behavior, context and return types. Materialize the public adapter once with the existing forwarding methods and private handle. Built-in HTTP construction consumes the typed builder directly. Resolve compatibility before reading options using private package capabilities. Mixed peers lacking the capability keep their original factory. If a logger or extension is found mid-capture, finish the ordinary factory from the captured values at that point, without restarting capture.

* The core owns immutable `ProviderConfig` with route id, normalized base and issuer origins, insecure-origin permission, editor and base header layers, limits, catalog policy, retry defaults, dialect, prompt cache key and codec ids. Only immutable SDK constants are global. Keep changing parts of custom dialects or policies as live host capabilities where the original retains references.
* A runtime-local generational slot owns this config plus `ProviderState` with a catalog revision, learned endpoint decisions, TTL/backoff, exchange generation, cached credentials, pending refresh and active secret-redaction lifetimes. Pin catalog and route revisions at the existing selection point. No adapter-global current request. An operation holds a lease until terminal cleanup. Drop uncommitted slots on exceptions. Reject stale or foreign handles. Release host references after the last lease, including during runtime disposal. Never hold a Rust borrow across reentrant JS.
* A binding-local capability set retains exact receivers and captured functions for stores, external cache, fetch, observers, loggers, clock and entropy. No JS values enter portable core. Retain the original options receiver for late reads such as discovery fetch at `copilot_adapter.rs:247`. Preserve the original capture point for exchange fetch separately. Keep JS-owned thrown values and Promise identity in the binding until handoff. Native standalone supplies equivalent Rust capabilities.
* Preserve order in the table, including optional presence check then second read, getters that return different values, iterators, own enumerable spreads, symbols and throws that suppress later reads. In particular read the prompt key before spreading dialect, and skip exchange-only reads for supplied caches. Rust performs validation between reads. Never stringify unknown options to obtain a fast path. Preserve receiver, original JS error or cause and synchronous throw versus rejection.
* Keep the store's revision and clone contract. Only the SDK-owned in-memory implementation may hold admitted data directly, with the original structured-clone semantics on exposure. Do not bypass a wrapper. Follow `copilot_token_cache.rs:68–157`: abort before lookup, read the live snapshot, match source credential **and revision** for a fresh entry, honor expiry, refresh interval, clock and margin. Existing in-flight sharing matches the source token. Each waiter races its own signal. Only the winning generation publishes or clears the slot. Preserve source rotation, failed refresh, concurrent waiters and external cache behavior. Never persist secret values in diagnostics, observer packets or shared caches.

## One logical generation, multiple attempts

Preparation owns a provider lease, selected model and limits, resolved route, credentials revision and immutable connection layers. Preserve public prepare and its reuse semantics. Create a **separate** generation per call using that preparation, including concurrent calls. Capture request fields in baseline order at first demand, including every enumerable parameter getter, toJSON and protocol-specific replay. A call owns a single encoded byte allocation, canonical URL, ordered headers, sensitive-name set, bounds, classifier, codec, frozen admission facts and retry ledger. A dispatch leases the bytes and creates only attempt-local overrides, cancellation scope, timeout, reader, decoder, usage and evidence. Credential refresh can replace auth headers without encoding unchanged input again. An actual input, route or codec change invalidates dependent facts. Never cache by mutable object identity. Keep the public object serializer and live custom codecs on their existing observable path.

Today `rust/core/src/provider_http/copilot.rs:8–51` compares the whole admission after `packages/core/src/internal/rust-host/http-effects.ts:25–33` serializes it. Replace that comparison with a typed generation reference. The built-in codec should write directly to the Rust-owned body in the same core instance. Where a protocol is separately loaded, import the encoded body once via the compatible binding and pin it. Do not assume WASM memories alias. Fetch still needs the original body type, including a string where observed. Retain a call-local immutable host string on first handoff if that avoids repeated decoding. Give custom fetch a fresh observable init and header view for every send. No retry may reuse a mutable user-visible object or a consumed stream.

### Transfer budget

[Arch16 trace and complete import histogram](../perf/arch16-provider-inventory.md#request-transfer-ledger), accepted b35 WASM artifacts. The six columns are **per operation**. P23 prepare and drain each divide by 201, P41 message by 98 per adapter, P1 origin by 200 generations and 100 lists. P1 cleartext is a separate refusal test. The reference adapter is a control. Counts overlap and cannot be added as total transfers. The last column specifies proposed built-in Copilot behavior, **not measurements**. Keep the reference unchanged.

| JS site or boundary | P23 prepare | P23 drain | P41 ref | P41 Copilot | P1 gen | P1 list | Proposed per corresponding operation |
|---|---:|---:|---:|---:|---:|---:|---|
| core/errors stringify / parse | 1/1 | 1.070/0 | 1/1 | 1/1 | 1/1 | 0/0 | 0 internal catalog or retry JSON, one public model projection when required |
| Chat stringify / parse | 0 | 2.368/.965 | 0 | 2/.5 | 2/.5 | 0 | 0 internal packets, one body encode per selected Chat generation |
| Responses stringify | 0 | 1.065 | 2 | 1 | 1 | 0 | 0 request/dialect packets, one body encode per selected Responses generation |
| provider-http stringify / parse | 0 | 0 | 0 | 2/1 | 0 | 0 | 0 internal classifier packets, one bounded error decode per error body |
| model-stream admission stringify | 0 | 2.070 | 1 | 1 | 1 | 0 | 0 per dispatch, one typed admission per generation |
| catalogPacket | 1 | 0 | 1 | 1 | 1 | 0 | 0 separate calls, one lookup in pinned revision |
| responsesSerialize / chatSlots | 0 | .532/.468 | 1/0 | .5/.5 | .5/.5 | 0 | 0 extra bindings when colocated, otherwise one chosen codec call |
| chatOperation | 0 | .965 | 0 | .5 | .5 | 0 | 0 internal endpoint packets, retain observable decisions |
| providerHttpJsBridge / providerHttp | 1/.498 | 0/1.070 | 3/0 | 5/1 | 2/.5 | 2/0 | 0 internal re-entries, dispatch via transport below |
| runOwned / coreJsGlue | .498/2.005 | 1.070/5.139 | 0/5 | 2/11.010 | .5/3.005 | 0/1 | One generation owner, no retry task or glue re-admission |
| randomDraw | 2 | 1 | 1 | 3 | 3 | 2 | Preserve each baseline entropy draw and order |
| observationPolicy / sdkJsGlue / callHost | 0 | 0 | 0 | 2/2/1 | 0 | 0 | Internal decisions local, preserve callbacks and receipts |
| Imported parse / stringify | 10.478/7.478 | 17.408/8.060 | 7/8.418 | 17/11.418 | 18/10.300 | 7/3 | No internal state round trips, retain wire and observable serialization |
| String out / in | 64.393/45.458 | 112.766/59.980 | 81.622/60.184 | 138.643/97.816 | 100.340/72.405 | 37.050/33 | One immutable body handoff to Fetch per generation, no repeated config text |
| U8 / JS array views | 1.995/0 | 8.741/2.070 | 2.847/1 | 3.694/1 | 7.500/1 | 1/0 | One bounded transfer per demanded host chunk, no admission views |
| Binding subset | 7 | 10.244 | 11 | 29.510 | 11.505 | 5 | One provider entry per public call plus real effect completions |
| Closure invocations / destruction | 37.896/.498 | 124.866/3.139 | 29.500/1 | 82.735/3 | 87.500/1.500 | 19/0 | Retain host callbacks, no internal per-attempt closure chain |
| Externref dealloc / free | 41.398/3 | 131.075/2.965 | 37.500/3 | 102.745/7.500 | 93.005/5.500 | 22/2 | Release real leases and buffers, no references for private admission fields |
| All imports | 1766.940 | 3056.468 | 1757.418 | 2981.908 | 2945.345 | 960.050 | Measure again, no inferred N-API equivalent |

For P23, retain **201** encodes (94 Chat, 107 Responses), **416** model dispatches and **215** retries. Retire **416** admission strings, 402 messageLeaf calls for owned messages, 194 endpointPath round trips and 430 helper calls where retry classification is internal. Replace 201 each of prepare, capability and catalog binding entries with one public prepare per operation plus genuine store effects. Retain 201 drain starts, 100 exchange paths and the same user callbacks. P41 Copilot has two hostHelpers calls per operation. Replace the synthetic redacted Response round trip on eligible errors with one sanitized envelope. P1 list has no generation body. Keep real discovery calls, refresh and catalog learning. For P41 and P1 generation expect one admission and one model dispatch each. For P1 cleartext require zero prohibited outbound sends.

For each Fetch dispatch budget one outgoing request and one response head, then one read and completion per demanded chunk plus EOF or cancellation. Keep both content-type reads and ordered selected header reads (`http-effects.ts:35–44`). Preserve attempt begin, terminal accounting, correlation, receipt order, visible usage and error delivery. Internal records stay in Rust until a public consumer needs them. Exact residual import totals depend on chunking, user hooks and toolchain glue. Measure them separately from these semantic counts.

## Arch19 transport contract

Keep the protocol machine in portable `rust/core/src/provider_http`, using `provider_copilot` for family decisions and the existing wire codecs for encoding, SSE and usage. Reuse run_prepared, session budgets and terminal accounting. The [standalone audit](../perf/arch16-standalone-audit.md) identifies the existing Host::fetch and ByteStream. Factor out the HTTP subset behind them so existing Host callers use an adapter to the same send implementation. Neither reqwest nor JS objects belong in protocol types.

Proposed interface inside core. Futures are local as in `io.rs:37–48,82–85`. Upload streams belong to individual attempts. Static dispatch keeps the body type concrete.

```rust
use crate::io::{AbortSignal, HostError};
use std::sync::Arc;

pub type Headers = Arc<[(String, String)]>;

#[allow(async_fn_in_trait)]
pub trait Chunks {
    async fn read(&mut self, abort: &AbortSignal)
        -> Result<Option<Vec<u8>>, HostError>;
    async fn cancel(&mut self) -> Result<(), HostError>;
}

pub enum Upload<S> {
    Absent,
    Bytes(Arc<[u8]>),
    Stream(S),
}

pub struct Request<S> {
    pub method: String,
    pub url: Arc<str>,
    pub headers: Headers,
    pub body: Upload<S>,
}

pub struct Response<B> {
    pub status: u16,
    pub headers: Headers,
    pub body: Option<B>,
}

#[allow(async_fn_in_trait)]
pub trait Transport {
    type Body: Chunks;

    async fn send<S: Chunks>(&self, request: Request<S>, abort: &AbortSignal)
        -> Result<Response<Self::Body>, HostError>;
}
```

Use an uninhabited stream type implementing Chunks for byte-only requests. Preserve ordered duplicate pairs until host normalization. Match Fetch's selected header values before classification. Distinguish absent, empty and streaming bodies. Allow one outstanding read after demand. None means EOF, an empty chunk still counts. Bound partial lines, events, pending output and total bytes in core. Drain pending events before pulling again. On early return await idempotent cancel and release the reader. Drop also releases resources on abandoned futures. Discard stale completions by attempt generation. Never retry a consumed upload without a fresh source. Reject unsupported streaming uploads before sending. Start with replayable JSON and streamed responses.

**Tokio.** Adapt `rust/host/src/lib.rs:29–43,71–130` to share a client per transport configuration and immutable request storage. Return on headers, poll on demand and race each send/read against cancellation. Use local Tokio execution standalone. For Node, pass owned sendable data and cancellation to the worker. Keep Rc-based AbortSignal, JS references and observer delivery on the JS thread. Permit one requested chunk over a bounded channel. Never block the event loop. Streaming uploads require the reverse demand guarantee.

**Fetch.** Use the direct executor at `rust/core/src/js_glue/host_effects.rs:77–115` and `packages/core/src/internal/rust-host/http-effects.ts:4–50`. Invoke the selected function with original receiver, URL, init, manual redirect and actual signal. Await the host promise once. Check redirect metadata before consuming status, headers and body. Return typed head and opaque reader lease. Call reader.read and reader.cancel directly. Keep thenable assimilation, iterator ordering and thrown values in JS. The Rust future suspends on I/O, timers or callbacks. No instruction stream, generic command exchange or second retry loop. Batch receipts only where no callback or exception affects the next decision.

### Eligibility and equivalence

Standalone Rust explicitly chooses TokioHost. For npm start with an internal experiment, off by default. Require explicit runtime opt-in, verified Node native carrier, built-in provider and equivalent network policy. Missing proof selects Fetch before dispatch. WASM, Edge, browser, Bun, supplied fetch (including wrappers), patched globals, custom dispatchers, raw Response consumers and incompatible hooks stay on Fetch. Never probe getters early. If global replacement cannot be detected safely, require a trusted host capability or stay on Fetch. Never switch transports after a send might have occurred. Qualify generation first, keeping exchange and discovery on existing paths.

| Risk | Required admission and evidence |
|---|---|
| Redirects | Apply identical origin, cleartext and URL checks before sending secrets. Disable following redirects and library retries. Preserve status, opaque redirect, redirected and URL mismatch guards. A second fixture listener must see zero requests. |
| Proxy and TLS | Match actual Node policy including HTTP_PROXY, HTTPS_PROXY, NO_PROXY, lowercase variants and runtime opt-in settings. Disable implicit reqwest proxy discovery for direct Node traffic. Require equivalent roots, extra CA, hostname verification, client certificates and TLS settings. Unknown or unrepresentable trust and proxy settings keep Fetch. Never weaken verification. |
| Wire shape | Compare method, URL, duplicate headers, content length, encoding, decompressed bytes, absent body, request ids and chunk bounds against a local recording server. Disable unmatched client defaults. Exclude routes where buffering or compression changes visible behavior. |
| Deadlines and abort | Core owns request, idle and backoff deadlines from identical start points. Disable additional client deadlines. Preserve abort reason identity and timeout precedence. Exercise pre-send, DNS/connect, headers, mid-SSE, early return, backoff and completion races. Require one terminal receipt and no retained listener, timer or socket lease. |
| Errors | Map transport faults to HostError then the same classifier. HTTP status remains a response. Bound and redact 4xx/5xx bytes before retaining causes, logs or events per `provider-copilot/src/adapter-fetch.ts:9–31`. Match 400 editor classification, 401 handling, 429 hints, partial output, malformed SSE and cause chains. Keep host-thrown objects in private attempt slots. Use Fetch where a native substitute cannot match public errors. |
| Observability | Compare dispatches, parent/span links, sequence, endpoint choice, model, usage coverage, retry reason, redaction, close and receipt order under scripted entropy and clock. Test inactive and throwing observers. No attempt on preflight refusal. Record selection privately without changing public payloads. |

## Delivery and stop rules

**Control first.** The [Arch16 provider baseline](../perf/arch16-provider-inventory.md#arch16-release-baseline) records functional parity on `2325a413` with no granted timing window. Establish the missing release measurements against TS `65bdc1d` under a quiet grant. Pair each PR with its integration parent per backend and retain the two fixed anchors to expose cumulative drift. Keep profiling separate. Never substitute Arch17 microseconds or historical imports for whole-test time.

Run P51 dispatch/ledger (110/100), P23 (100), P1 origin/cleartext (100 each), P41 message (98 matched pairs) and MCP cold and warm 12/160 (refresh plus 3/40 calls, one revision, peer-equal output). MCP guards the shared runtime. Use five warmups and 15 measured MCP samples per round. Rotate order across ten paired rounds, five each direction, fresh processes per group. Report median candidate/control wall and calling-thread CPU ratios with paired bootstrap 90% intervals. Include total CPU across workers, throughput, p50/p95 end-to-end, cold start, allocations and bytes, peak and terminal RSS, heap and WASM linear memory. Keep controlled loopback trials separate from properties with injected fetch, which must never select reqwest.

| PR | Narrow change | Additional exit evidence |
|---|---|---|
| 0 | Record controls and counters | All 510 primary seeds per lane and all MCP checks equal. Reconcile P23 201/416. Record native and WASM counts separately. |
| 1 | Adapter handle and direct built-in HTTP construction | One admission, zero private factory re-entry. Recover half the isolated adapter excess on matched Arch17 inputs (about ≤194/239 µs native/WASM on that machine). Replay 11,993 reads, nested construction, duplicate packages, mixed peers and failed capture cleanup. |
| 2 | Credential cache and local store ownership | Recover half the isolated store excess (about ≤39/48 µs), unchanged counting-store calls. Race rotation, revision-only changes, stale completions, shared waiters, external caches and disposal. Zero cross-adapter leakage. |
| 3 | Generation and typed admission | 201 P23 encodes, zero internal admission strings on eligible calls, 416 dispatches. Report eligible fraction and fallback reasons. Lower paired P23 CPU with unchanged P51 ledger, P41 errors, P1 routing and exact bytes. |
| 4 | Transport extraction with Fetch first | Identical getter and reader traces including content-type twice. One demand at a time, one close, identical byte/event/receipt transcripts on native, WASM and Edge. |
| 5 | Standalone Responses over Tokio | Cargo binary without Node, two turns with committed history, validated Rust tool closure and second model round. Split UTF-8, slow sink, disconnect, abort and error fixtures. The [10–16 engineering day estimate](../perf/arch16-standalone-audit.md#estimates-and-acceptance) covers the full standalone slice including session and tools. Production Codex OAuth is additional. |
| 6 | Experimental Node opt-in | Same loopback server and transcripts on Fetch and reqwest. Pair concurrency 1/8/32 and a 10,000-call cancellation and rotation soak. Require lower total CPU, p95 within ceiling and stable live handles, queue bounds and memory after drain. Zero native sends with injected fetch. |

Block observable mismatches, secret exposure, unbounded growth and duplicate effects. Hold any median regression above +3% in any lane. Investigate reliable smaller losses. Treat intervals spanning the ceiling as inconclusive and repeat under grant. Keep a performance path only if its intended metric improves beyond noise without shifting cost to another phase. Drop the extra representation if setup gains vanish on first use. Narrow eligibility or abandon reuse if mutable input requires reserialization. If reqwest cannot demonstrate both network equivalence and whole-operation gains, keep Fetch in npm and Tokio standalone.
