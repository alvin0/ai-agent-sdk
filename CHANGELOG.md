# Changelog

All notable changes to the AI Agent SDK are documented in this file.

## Unreleased

The [upgrade guide](docs/upgrading-to-rust-core.md) lists what a host has to check.

### Added

- Managed teams: `messageBoard` gives the members channels with posts, replies and subscriptions, and
  `memory` gives them a shared memory. Both are off until they are set, and both can be stored with a
  memory store. See [multi-agent.md](docs/multi-agent.md#a-message-board-for-managed-teams).

### Changed

- The SDK takes its decisions in Rust now: a native add-on on Node.js and Bun, WebAssembly in browsers,
  on edge runtimes and on Deno. The TypeScript API stays the same, and both give the same results. Rare
  cases with another result than before, such as options with a wrong type, are listed in
  [upgrade-check-0.1.19.md](docs/perf/upgrade-check-0.1.19.md#what-is-still-different) and
  [callback-parity.md](docs/perf/callback-parity.md).
- Eight optional packages `@alvin0/ai-agent-sdk-core-native-*` hold the add-on for macOS, Windows and
  Linux with glibc or musl. Without them the SDK runs on WebAssembly.
- The installation is larger: 37.6 MB for the core and 21.7 MB for the add-on to download. The module for
  edge bundles has 9.0 MB after compression, which is more than some platforms allow. Engines without
  WebAssembly are not supported any more.
- Options are read once when an API is called. Getters and proxies on option objects are no longer re-read. Program turn options and grants use this entry snapshot.

## 0.1.19 - 2026-12-03

### Added

- `RuntimeAgentSession.close()` permanently closes a standalone session and fires
  `SessionEnd` once for a started lifecycle. It rejects during active work, so
  callers can wait with `whenIdle()` before closing. The team owns member sessions.

- Lifecycle hooks in core. Pass `lifecycleHooks` (one `HooksConfig` or an array) to runtime agent
  definitions, runtime or `defineAgent()` sessions, `runAgent`, and managed teams. Runtime definitions
  register their hooks before session hooks. The 21 events include `SessionStart`, `SessionEnd`,
  `UserPromptSubmit`, `PreToolUse`, `PermissionRequest`, `PermissionDenied`, `PostToolUse`,
  `PostToolUseFailure`, `PostToolBatch`, `Stop`, `StopFailure`, `PreCompact`, `PostCompact`,
  `SubagentStart`, `SubagentStop`, `TaskCreated`, `TaskCompleted`, `InstructionsLoaded`,
  `PreModelSwitch`, `PostModelSwitch` and `Notification`. Hooks compile onto the existing tool
  interceptors, turn hooks and approval broker, so a hook decision goes through the same policy path
  as a direct call.
  - Matchers are an exact name, a `|` list, `'*'` or an unanchored `RegExp`, tested against the
    field `HOOK_MATCH_FIELD` names for the event.
  - Matching handlers run concurrently. `PreToolUse` resolves deny > ask > allow, `PermissionRequest`
    resolves abort > deny > allow, `block` wins and `additionalContext` is concatenated. Conflicting
    `updated*` outputs count as a hook failure.
  - `continue: false` stops the run with its `stopReason`. `systemMessage` reaches the application as
    a `hook-system-message` run event and never reaches the model.
  - Each handler has a deadline (`DEFAULT_HOOK_TIMEOUT_MS`, 60 s), an `onFailure` policy
    (`ignore` by default, or `block`) and an optional fire-and-forget `async` mode: the event does
    not wait, and only `systemMessage` and `additionalContext` are delivered, on the next step. `Stop` hooks may continue the run at most `DEFAULT_STOP_HOOK_CONTINUATION_LIMIT`
    (8) times; `stopHookActive` tells the handler it is running for a continuation.
  - `defineHooks`, `HOOK_EVENT_NAMES` and the per-event input and output types are exported from
    `@alvin0/ai-agent-sdk-core/agent`. See the [hooks guide](docs/hooks.md).
- `@alvin0/ai-agent-sdk-hooks-node` runs hooks out of process with the Claude Code wire protocol.
  `commandHook` runs a command with snake_case JSON on stdin: exit 0 returns JSON or plain text,
  exit 2 blocks with stderr as the reason, and any other exit raises `HookHandlerError`. `httpHook`
  POSTs the same payload to an endpoint. `loadHooksSettings` merges the `hooks` blocks of
  Claude Code style settings files into one `HooksConfig` and honours `disableAllHooks`.
- Experimental code mode packages:
  - `@alvin0/ai-agent-sdk-code-mode` defines the `CodeModeExecutor` contract and `createCodeModeTool`.
  - `@alvin0/ai-agent-sdk-code-mode-quickjs` provides `createQuickJsCodeExecutor`, a QuickJS/WASM executor in a Node worker.

  Enable code mode with `experimentalCodeMode`: `codeMode({ executor })` in the runtime configuration, then `true` or a grant object per agent or session. Programs call other tools only through the scheduler's nested tool port; `experimentalPrograms` remains the lower-level grant seam. Children go through the same policy, approval and interceptor stages as direct calls. A missing executor fails closed with `EXECUTOR_UNAVAILABLE`. Defaults are 60 s wall clock and 5 s guest CPU. This promotes the `samples/programmatic-tools` executor to packages.
- Configure experimental code mode per agent with a shared runtime executor and narrower session grants.
  QuickJS accepts fenced code, arrows and final expressions, closes logs before projection, fills omitted limits, rejects `wallMs` and `cpuMs` above the platform timer limit, reports named and aggregate usage separately,
  and excludes child approval and user-input waits (only the body for custom human-facing tools) from turn, executor and program deadlines.
- Code mode exposes granted tools as `tools.name(args)` with TypeScript declarations refreshed each model round.
  Use `exposure: 'code-only'` on a program grant to require calls through the program.
- Code mode and program grants accept `{ source }` selectors and up to 256 existing tools. Missing names consume no slots.
- Publish a single experimental MCP `code` tool over explicitly granted local and upstream tools. Each request releases its pinned upstream generation on completion, rejection, or cancellation. Discovery fits custom descriptions and grant notes within 16 KiB. Calls report oversized grants and preserve public child interceptor errors while redacting internal exceptions.

### Changed

- A forced `toolChoice` naming a child hidden before any model request now raises `TypeError`. Managed leads can force a visible program tool. Final requests validate their effective choice.
- Native tools remain model-facing, and active explicit grants naming them raise `TypeError`.

### Fixed

- Narrowing a code grant preserves agent-level `code-only` visibility for inherited grants of any size. Visibility resolves once per catalog snapshot.
- Program tool names can no longer collide with reserved SDK mode control names. Completion controls always stay at the top level. A concluding child ends the turn after the program result enters history.
- Resuming with code mode disabled restores normal tools and retracts SDK-owned program declarations once.
- Code mode shows executor-specific call syntax, guides sampling and aggregation, and includes JSON diagnostics on every program failure.
- The Node observation journals write segments with explicit offsets instead of append-only handles.
  Windows cannot truncate an append-only handle, so a failed write could not be rolled back there;
  a retried write now resumes at the committed size.
- On Windows, replacing a journal cursor retries a bounded number of times when another process
  (antivirus, the search indexer) briefly holds the file open, instead of failing the commit with
  `EPERM`.

## 0.1.18 - 2026-11-19

### Added

- Added the Antigravity OAuth provider and Node login CLI.
- Added experimental Codex Images generation and an image tool for agent sessions.
- The decision tool-routing benchmark can compare TypeSafe with native OpenAI Decisions using
  `--arms typesafe,openai-native`. The benchmark and live decision smoke use `OPENAI_API_KEY` when
  set and otherwise use the project-local Codex login. Decisions access depends on the account.

### Fixed

- Closing a model stream iterator before its first read now settles the call report without
  dispatching a provider request. When an attempt report omits counters already received on the stream, the
  call report preserves those counters as partial usage. A teardown timeout also preserves known usage.
- OpenAI Responses, Chat Completions, Anthropic Messages and Gemini Interactions now report
  `MALFORMED_RESPONSE` when an SSE frame contains a JSON array, `null` or a primitive.
- TypeSafe accepts probabilities rounded independently to hundredths when the underlying
  distribution can account for the reported score. `validateDecisionResult` exposes this behavior
  through the optional `probabilityPrecision: 'hundredths'` setting. Native OpenAI Decisions
  enforces limits of 400 questions, 255 options per choice and 10 levels per score before dispatch.
- The Node HTTP/2 transport preserves caller cancellation while waiting for response headers.
  Concurrent `close()` calls wait for active streams, and Node stays alive until explicit shutdown
  completes. Concurrent Codex and Copilot credential writes to the same file are queued in-process.
- Node observation journals capture batch contents before callers can mutate them, reject reuse
  of a batch ID with conflicting contents, and reclaim expired acknowledged data before retrying
  a write at capacity. The browser exporter releases completed IndexedDB staging operations.
- MCP and A2A release operation timers after completion and preserve caller cancellation through
  response-body reads and tool execution. Cancelling an MCP agent during startup now observes
  a late rejection from the agent.

### Performance

- Replaying 32,000 buffered session events took 4.81 ms, down from 323.11 ms in a local benchmark
  of the built SDK. A separate small-session benchmark measured 2.6% lower median paired throughput.
- MCP reuses compiled validators for unchanged tool schemas and refreshes them when the schema
  changes. Core tools and HTTP request loggers clear completed deadlines. In a 5,000-call core
  tool benchmark with long deadlines, heap growth after settling and garbage collection fell
  from 6.07 MB to 0.11 MB.
- The Node runtime journal avoids freezing records during internal retention scans and checks
  only the completed batch receipt on delivery. In a local disk benchmark, delivering 100 batches
  of 32 events took 3.28 seconds, down from 3.97 seconds.

### Security

- Observation redactors now cover strings nested inside content objects and arrays. Codex and
  Copilot credential-file errors suppress parser details that could expose stored secrets.
- Sandbox escalation approvals snapshot the granted paths and access modes. Later edits to the
  caller's entries cannot widen the approval. MCP checks the actual bytes of incoming request
  bodies, and Node instruction discovery enforces its byte limit even when a file grows during a read.

## 0.1.17 - 2026-11-16

### Added

- Reasoning from OpenAI-compatible endpoints other than OpenAI. Chat Completions now reads
  reasoning from `reasoning` (OpenRouter, Ollama, newer vLLM) as well as `reasoning_content`, and
  splits a `<think>…</think>` block that opens `content` into a reasoning block (a local server
  without a reasoning parser); a tag later in the content stays text. Reasoning is sent back on
  the assistant messages of the tool loop in progress, so thinking models such as DeepSeek keep
  their chain of thought across tool calls. Content held back while a tag is undecided is
  released before a refusal, and a `</think>` cut off by the token limit is dropped rather than
  kept as reasoning. The new `compat.reasoningReplay` option
  (`ChatCompletionsDialect.reasoningReplay`, optional) controls this: `'auto'` (default, also
  when absent) replays only reasoning the same model produced on the same endpoint, the way it
  arrived (`reasoning_content`, `reasoning`, or `<think>` tags back inside `content`), so a
  failover (even to a member serving the same model id) or model switch never sends a field the
  new endpoint did not offer; `'reasoning_content'` or `'reasoning'` forces a field; `false`
  turns replay off. The endpoint is recognised by a `replayState` marker the translator now puts
  on the `finish` chunk of a response that produced reasoning, which core already drops for
  another adapter or failover member. Application-injected notes mid-loop do not end the turn. `compat.thinkTags:
  false` (or `createOpenAiChatCompletionsProtocol({ thinkTags: false })`) disables tag reading;
  the Copilot provider and an OpenAI adapter pointed at `api.openai.com` disable it by default.

- Structured output from servers that misfile it as reasoning. When a request asks for JSON
  (`outputFormat: json_schema`) and a vLLM-style reasoning parser returns the whole JSON answer
  as reasoning with no text (seen live on DeepSeek V4 behind FPT AI Marketplace), the Chat
  Completions, Responses and Anthropic Messages translators also emit it as the answer text.
  Reasoning read from `<think>` tags is the model's own scratch work and is never recovered.

- Codex remaining usage. `getCodexUsage({ authStore })` in `@alvin0/ai-agent-sdk-provider-codex`
  reads the account's usage from the endpoint the Codex CLI's `/status` uses, without spending
  any: per plan window (`rateLimit.primary`, five hours; `rateLimit.secondary`, one week on
  current plans) the used and remaining percentage, window length and reset time, plus
  credits, separately metered and code-review limits, and per-model availability. Tokens are
  refreshed when due; redirects are refused, the body is size- and time-bounded, and the
  email, user and account ids the endpoint returns are dropped. A failed request throws
  `CodexUsageError` (`CODEX_USAGE_UNAUTHORIZED`, `_HTTP`, `_TIMEOUT`, `_NETWORK`, `_REDIRECT`,
  `_TOO_LARGE`, `_MALFORMED`); credential and refresh errors keep their own types.
  `parseCodexUsageHeaders()` reads the same figures from the `x-codex-*` headers of any model
  response, and `codexUsageUrl()` derives the endpoint from a custom `baseUrl`. In
  `@alvin0/ai-agent-sdk-auth-node/codex`, `getCodexNodeUsage({ account? })` uses the
  project-local credentials, and `ai-agent-sdk-codex-login --usage` (`pnpm
  provider:codex:usage`) prints them.

- `ModelCallReport.firstOutputMs` and `AttemptUsageReport.firstOutputMs` record the time from
  the call (or physical attempt) start to its first output chunk — a text, reasoning, image or
  tool-call delta, or a completed block. Together with `durationMs` and `reported.outputTokens`
  they give time to first output and output throughput:
  `outputTokens / ((durationMs - firstOutputMs) / 1000)` tokens per second. The field is omitted
  when a call produced no output, is truncated to whole microseconds, never exceeds `durationMs`,
  and is kept on `RunReport.modelCalls`. Times are taken when the caller pulls each chunk, so a
  slow consumer lowers the measured rate. Treat throughput as unknown when the streaming window
  is near zero (a buffered, non-streaming response delivers everything at once) or when
  `reported.outputTokens` is missing (`estimated` may hold an estimate). `reasoningTokens` is a
  subset of `outputTokens`; a model that reasons without streaming reasoning content spends
  those tokens before its first chunk, so subtract them for a visible-output rate. After a
  retry, the call-level window can start in a failed attempt while `reported` sums every
  attempt; use the successful attempt's `firstOutputMs`, `durationMs` and `reported` instead.
  The delivery sanitizer rejects a `firstOutputMs` above `durationMs`.

### Fixed

- Responses: raw reasoning (`reasoning_text` parts, as vLLM, gpt-oss and DeepSeek gateways
  return it) was sent back on the next request as a `summary_text`, so the model read its own
  thoughts as a summary. It is now replayed as `reasoning_text` with an empty summary, and the
  done item's `reasoning_text` is used when a server sends no reasoning deltas. Raw reasoning
  known only from deltas (the done item carried just its id and `encrypted_content`) or from an
  item without an id is no longer resent as a summary either.

- Error messages from gateways that put the real reason in `description` beside a generic
  `message: "Bad request"` (FPT AI Marketplace and similar fronts) now read
  `Bad request: Invalid image URL` instead of `Bad request`, in both the shared and the Chat
  Completions error parsers, and for errors a Chat Completions endpoint inlines into a 200
  stream.

- The shared error mapping and the Chat Completions error helpers now agree exactly. A
  `{"error": "plain string"}` body keeps that string as the message on every provider instead of
  a generic `HTTP 4xx` one. A content-filter rejection (`content_filter`, `content_policy`) is
  `INVALID_REQUEST` on every path (HTTP 400/422, an error inlined into a stream, and a
  `content_filter` finish), so it is not retried, does not fail over, and does not put the member
  in cooldown; `chatCompletionsErrorCode` previously returned `UNSUPPORTED_CONTENT` for it, and
  `isContentFilteredError` remains available for callers that want to tell it apart. An error
  inlined into a Chat Completions stream is now classified by its wording (quota and context
  window are terminal, so a context overflow reported mid-stream triggers compaction rather than
  five retries), reads `detail` and plain-string payloads like the HTTP parser (a plain string is
  classified by its wording too, since there is no status to go by), and is otherwise
  `SERVER` (retryable); `chatCompletionsStreamError` is the function the translator raises, and
  its residual code is `SERVER` instead of `MALFORMED_RESPONSE`. `chatCompletionsHttpError` names
  only the endpoint's origin in its fallback message, never the path or query.

## 0.1.16 - 2026-11-06

### Added

- `failoverProviderPlugin()` (and the adapter-level `withFailover()`) in
  `@alvin0/ai-agent-sdk-core` serve one route from several provider plugins in priority order —
  more Codex or Copilot accounts, API-key providers, or a mix — so an expired or rejected
  credential, an exhausted quota, a rate limit or an outage moves a call to the next member instead
  of failing it. A call moves on only before content was streamed; the failed member cools down
  (`FAILOVER_POLICY`, or the provider's `retry-after`) and calls return to the first member once it
  is available again; `onFailover` reports each switch. Replay state is returned only to the
  member that produced it. `ai-agent-sdk-codex-login` and
  `ai-agent-sdk-copilot-login` take `--account <name>` to sign in extra accounts
  (`.providers/.<provider>/accounts/<name>.json`), selected with the new `account` option of
  `codexNodeProviderPlugin()` / `copilotNodeProviderPlugin()`.
- Codex browser login, without device authorization: `createBrowserAuthorization()` and
  `completeBrowserLogin()` in `@alvin0/ai-agent-sdk-provider-codex` (authorization code with PKCE
  S256 and a checked `state`), and `runBrowserLogin()` in `@alvin0/ai-agent-sdk-auth-node/codex`,
  which listens on `http://localhost:1455/auth/callback` (loopback only) as the Codex CLI does.
  `ai-agent-sdk-codex-login --browser [--port <n>]` (`pnpm provider:codex:login-browser`) uses it;
  device-code login stays the default. On Windows the login CLIs now open URLs with
  `rundll32 url.dll,FileProtocolHandler`, so an OAuth URL is no longer cut at its first `&`.
- `createNodeHttp2Fetch()` from `@alvin0/ai-agent-sdk-auth-node/http2` is a provider `fetch` that
  multiplexes concurrent requests as HTTP/2 streams on shared `node:http2` sessions. Node 26's
  built-in `fetch` serializes POSTs on an established HTTP/2 session (nodejs/undici#5390), so
  concurrent streamed model calls to one provider ran one after another; in a live check, 20
  concurrent streamed runs took 11 s instead of 186 s. Origins without h2, `http:` URLs and
  connection failures fall back to the global `fetch`; an origin that does not negotiate h2 is sent
  straight to the fallback for `fallbackTtlMs` (default 5 min), and one whose connect failed for
  another reason (DNS, refused, timed out) for at most 5 s, so one transient failure does not move
  an origin off HTTP/2 for minutes. A response body nobody is reading keeps its stream slot but no
  longer keeps the process alive, and, as with `fetch`, a body nobody holds any more (its `Response`
  and any kept `response.body` garbage-collected before anyone started reading it) cancels the
  stream, releasing its slot, even while the server keeps it open; a kept `response.body` stays
  readable. A new `bodyTimeoutMs` option (default 5 min, as undici's `bodyTimeout`) fails a body
  whose server sends nothing for that long while the body waits for data, and resets its stream,
  so a body that is dropped but not yet collected cannot hold its slot forever. Installing a transport (`createNodeHttp2Fetch()` or the default one) as `globalThis.fetch`
  itself no longer recurses: its fallback uses the `fetch` it replaced. An abort
  while a session is still connecting rejects at once, a response that the server completes
  before stopping the upload is still readable, and requests after `close()` reject instead of
  using the fallback.
- Core exports `TextAccumulator`, an append-only text builder for stream translators that keeps
  memory near the text size instead of retaining one string node per streamed delta.
- Core exports `AbortRace`, which races every read of a stream loop against one abort signal
  with a single listener; the agent loop and the HTTP provider transport share it.
- Core exports `IdleTimer` (and `MAX_TIMER_MS`), a per-chunk re-armable idle deadline with one
  pending timer whose delays are clamped to the timer range; the agent loop's model idle timeout
  and the HTTP provider's stream idle deadline share it.

### Changed

- `codexNodeProviderPlugin()` and `copilotNodeProviderPlugin()` (and the deprecated Codex Node
  adapter and plugin) use a shared `createNodeHttp2Fetch()` transport when no `fetch` is passed.
  They keep the platform `fetch` when a caller supplies one (`fetch: globalThis.fetch` opts out) or
  when `HTTPS_PROXY`, `HTTP_PROXY` or `ALL_PROXY` is set, since the transport does not use proxies.
  Each request also uses the global `fetch` while the application has replaced it (MSW,
  `vi.stubGlobal`, nock, a fetch-patching instrumentation — before or after this package loaded)
  or installed its own global dispatcher with `setGlobalDispatcher` (a `ProxyAgent`,
  `EnvHttpProxyAgent`, `MockAgent`, or an `Agent` with custom `connect` options such as a CA),
  which the transport would otherwise bypass.

### Fixed

- Copilot endpoint routing now reads the catalog's top-level `supported_endpoints` list (the shape
  `/models` currently returns) when `supports.responses` is absent, so models such as `gpt-6-luna`
  that only serve `/responses` are no longer sent to `/chat/completions`.
- The HTTP/2 transport sends a default `user-agent` like Node's `fetch`; GitHub's API rejected the
  Copilot token exchange without one.
- The HTTP/2 transport resets an aborted request or a cancelled body with `CANCEL` instead of
  `INTERNAL_ERROR`, and no longer resets an exchange that already finished when its signal is
  aborted afterwards (as the Copilot stream reader does on cleanup).
- Reading a streamed model response costs less than half the CPU per delta on long streams and
  far less memory (in-process benchmark, 20 streams × 20,000 deltas: about 37 → 17 µs per delta
  and a heap peak of about 258 → 65 MB). Every event was structured-cloned and deep-frozen twice;
  plain event data is now copied and frozen in one pass and an existing snapshot is not copied
  again. The provider idle deadline no longer races each read against one long-lived promise,
  which accumulated a reaction per read for the life of the stream, and no longer resets a timer
  per chunk; abort races register one listener per stream instead of one per chunk; byte limits
  are measured without encoding each event; and raw SSE frames are retained only when a
  `responseLogger` is configured.
- A long streamed response no longer holds several times its own text in memory. The block
  assembler and the Anthropic Messages, Responses, Gemini Interactions and Chat Completions stream
  translators built text and tool arguments with `+=`, which kept one string node per delta; they
  now use the new `TextAccumulator` from core, which joins deltas into flat strings in batches.
  One 90,000-delta stream retained about 6.5 MB before and 2 MB after (about 75 → 16 bytes per
  6-byte delta).
- Runtime observation and the legacy observation bus no longer grow slower or hold more memory
  under high concurrency. Operational runtimes previously retained every event until close, so
  the queue filled to its limits, eviction scanned the whole queue on each admission, and
  critical evidence was then rejected. Delivery now drains in the background once a full batch
  is queued and drains each finished run, without awaiting it on capture. A background step
  yields to a checkpoint, flush or shutdown queued behind it between batches, so their deadlines
  wait for at most one batch in flight. A failing exporter pauses only itself, with exponential
  backoff (250 ms to 30 s) on the monotonic clock: background steps keep delivering to the other
  exporters and call it again once its pause ends (the drain wakes itself then, on a timer that
  does not keep the process alive, rather than waiting for the next capture). Its first two consecutive failures are
  tentative: its best-effort events stay queued for the next attempt instead of being dropped and
  nothing is reported, so a sink that is back within those pauses loses nothing. From the third it
  counts as down: failures are recorded in health, and it is probed once per pause. Its best-effort
  events stay queued for it while the queue is less than half full, and drain once it is back;
  from half full they are settled as failed without calling it, so a sink that stays down is
  neither hammered nor fills the queue for the others. Any delivery by that exporter resets it. A
  background step's own deadline never counts as a flush timeout; an explicit flush, checkpoint or
  shutdown always calls every exporter and records and settles failures. The observation bus and
  the runtime delivery scheduler share one background-drain implementation.
- A failing reliable or audit exporter now also pauses background drains when run checkpoints
  fail, not only when a background step fails. Checkpoints still attempt delivery, but a finished
  run no longer re-sends every failed batch to a sink that is down.
- HTTP providers share one in-flight model-catalog discovery between concurrent cold callers.
  Many runs starting at once, or a catalog TTL expiring under load, previously sent one catalog
  request per run. A cancelled leader hands discovery to the next caller without recording a
  failure.
- Queue admission, eviction choice, lookup and removal are O(1), including while an export task
  protects most evictable entries (a required sink is down). Each event and run terminal record is
  serialized once for its size; batch packing and batch creation use exact wire sizes summed from
  those, without serializing items or the batch again. Health reads no longer copy the queue.

### Changed

- A runtime or bus with no exporter registrations still validates and counts admitted events
  but does not retain them, since they have nowhere to be delivered. A runtime still reports a
  repeated event or terminal record as `existing` within its last `maxEvents` admissions.

## 0.1.15 - 2026-11-02

### Fixed

- Responses usage normalization subtracts both cache-read and cache-write subsets from input
  tokens before accounting for separate buckets. Nonzero cache writes no longer double count
  against the provider's total or incorrectly trigger `USAGE_INVALID`. Malformed and overlapping
  counters remain subject to accounting validation, including on incomplete and failed responses.

### Security

- MCP packages depend on `@modelcontextprotocol/client` and `@modelcontextprotocol/server` 2.4.0
  and `@modelcontextprotocol/node` 2.1.2, which resolve patched `zod`, `hono` and
  `@hono/node-server` releases for the reported memory-exhaustion and HTTP transport advisories.
- The Next.js samples use `next` 16.4.3 and the Hono samples use `hono` 4.13.14.

## 0.1.14 - 2026-10-21

See [upgrading to 0.1.14](docs/upgrading-to-0.1.14.md).

### Added

- Added opt-in `imageRetention` for session histories and model requests. Old images become
  provider-neutral text placeholders; `persist: 'drop-pruned'` also removes their bytes from
  history and snapshots. Model-run policy resolution and per-image size/placeholder work are
  cached across rounds; session counters report request and persisted pruning.
- Tool failures now include their stable code in model-visible content by default. Configure
  `toolErrorRendering` to customize the text or set it to `false` for legacy message-only text.
  Interceptor-authored error content is left as written.
- Skill discovery skips invalid candidates individually and emits bounded diagnostics through
  `onSkillDiagnostic`. `strictSkillCandidates: true` restores all-or-nothing validation; public
  candidate bounds are exported for providers. `validateCandidate()` reports typed
  `SkillCandidateValidationError.reason` values.
- Added the `getUsageTotals()` accessor for stable input, output, cached-input and reasoning
  counters while preserving the complete `RunUsageReport` shape.
- Session `hooks.beforeCompletion` is an application completion gate. It runs after a voluntary
  model stop and before empty-answer recovery; it and `onTurnEnd` may return
  `{ kind: 'continue', messages }` with app-sourced user messages to continue the same turn and
  run with the remaining budgets. The batch is validated and appended atomically. The type is
  exported as `TurnEndDecision`.

### Changed

- Model-visible tool failures default to `[CODE] message` instead of `Error: message`. Set
  `toolErrorRendering: false` to keep the earlier text.
- Skill discovery no longer fails the whole catalog for one invalid provider candidate; the
  candidate is skipped and reported through `onSkillDiagnostic`. Set
  `strictSkillCandidates: true` for the earlier all-or-nothing behavior and errors.
- Bun native transport errors (`ECONNRESET`, `ETIMEDOUT` and similar) without an SDK failure
  envelope are classified as network failures instead of malformed foreign model errors.
- Turn operations that end in an error now carry the failure in their accounting record.
- `@modelcontextprotocol/server` and `@modelcontextprotocol/client` are 2.3.1, which fixes
  high-severity advisories for shared transports and oversized request validation.

### Fixed

- `drop-pruned` image retention keeps the stored-byte total exact: the placeholder size was
  undercounted by one byte per pruned image, and image blocks with extra fields, a non-string
  `detail` or non-base64 data are now measured exactly instead of estimated or rejected.
- Image retention counts only images it can replace, so an image inside an extension block no
  longer causes a newer image to be pruned in its place.
- A tool span is ended once when publishing a result fails after the span closed, for example
  when the additional-context message no longer fits in history.
- A custom `toolErrorRendering` that returns blank text falls back to `[CODE] message`.
- An empty continuation no longer bypasses managed-lead settlement or deep-mode completion
  checks.
- Plugin skill candidate text is bounded in UTF-8 bytes as well as characters again.

## 0.1.13 - 2026-10-17

See [upgrading to 0.1.13](docs/upgrading-to-0.1.13.md).

### Breaking

- Run-stopping limits are now opt-in. A run no longer stops part-way through by default and
  wastes the tokens it has already spent. To bring a limit back, set it to a number:
  - **Counts:** `maxTurns`/`maxSteps` and `maxToolCalls` now default to `'auto'`. The old defaults
    were 16 and 64. The run ledger's `maxModelCalls`, `maxAttemptsPerCall`, `maxToolCalls` and
    `maxSerializedBytes` are now unlimited by default.
  - **Loop guards are warn-only:** `repeatToolLimit`, `toolCycleLimit` and `maxConsecutiveToolErrors`
    default to `'auto'`. The repeat and cycle reminders now fire at every multiple of
    `repeatToolWarningAt` and `toolCycleWarningAt`. A new `consecutiveToolErrorWarningAt` setting
    (default 4) tells the model to change approach after repeated failures.
  - **Total-time limits:** these are now opt-in and have no default deadline:
    - `modelTimeoutMs`
    - `maxToolDurationMs`
    - `hookTimeoutMs`
    - managed `workerTimeoutMs`
    - team `operationTimeoutMs`
    - collaboration `joinTimeoutMs`
    - the HTTP transport's `requestTimeoutMs`
    - the step deadline in `runToolCalls`
    - `dispatchToolCall`'s `defaultTimeoutMs`
    - compaction `summaryTimeoutMs`

    An opt-in deadline above 2147483647 ms is rejected, because timers would fire it after 1 ms.
  - **Work waits:** these also have no default deadline now:
    - `request_user_input` (`userInputTimeoutMs`; it was 10 minutes)
    - `wait_agents` and `awaitWorker` (`waitTimeoutMs`; it was 120 seconds)
    - managed `spawnTimeoutMs` (it was 30 seconds)
    - skill operations (`skillOptions.operationTimeoutMs`; it was 120 seconds)
    - MCP client `toolCallTimeoutMs` and `operationTimeoutMs`, including HTTP/SSE requests (they were 120 seconds)
    - MCP server `operationTimeoutMs` (it was 10 minutes)
    - A2A client `timeoutMs` (it was 120 seconds) and server `taskTimeoutMs` (it was 10 minutes)
    - decision-adapter `timeoutMs` (it was 30 seconds)
    - OpenAI and TypeSafe decision adapter `requestTimeoutMs` (it was 30 seconds)
    - runtime memory load/commit callbacks (it was 30 seconds)

    A tool `timeoutMs` above the timer maximum is clamped to it instead of firing after 1 ms.

    Where a library needs a numeric timeout, the default is the timer maximum, 2147483647 ms.
    Teardown, dispose, observer and credential/catalog setup bounds are unchanged.
  - **Removed dead options:** the deprecated `holdWaitMs` option, which was ignored, is gone, along
    with the unused `DEFAULT_HOLD_WAIT_MS` and `DEFAULT_WAIT_TIMEOUT_MS` exports. Delete them from
    host code. `DEFAULT_MIN_WAIT_TIMEOUT_MS`, `DEFAULT_WORKER_CLOSE_TIMEOUT_MS` and
    `DEFAULT_SPAWN_SETUP_TIMEOUT_MS` stay, because they still prevent wait spinning and bound
    close/cleanup.
  - **Hung model calls:** these are still caught. The new `runtimeLimits.modelIdleTimeoutMs`
    (default 10 minutes) resets on every stream chunk and only cuts a stream that has gone silent.
    The HTTP `streamIdleTimeoutMs` still applies, and `maxModelStreamEvents` is now opt-in, since
    response bytes already bound memory.
  - **Lead synthesis:** when the lead keeps yielding without new worker reports, the managed team
    no longer fails with "Lead synthesis stalled". It records the `synthesis` budget as exhausted
    and returns the lead's latest answer.

- `wait_agents` now waits until its targets settle by default (it was 30 seconds), and a
  model-requested wait has a 10-second floor (it was 5). Set `waitTimeoutMs` / `minWaitTimeoutMs`
  to bound waits again.

- After a host/protection progress stop, `progress_updates` now returns a tool error for the
  rest of that managed invocation, including synthesis wakes, except idempotent `stop: true`.
  Hosts should start a new `run()`
  for a new user message to permit scheduling again. Public host method signatures are unchanged.
- Narrow the unreleased `stopProgressUpdates(reason)` host argument to `host` (default),
  `run-ended`, or `aborted`. Runtime-only reasons now throw `TypeError`. Raw lead calls stop
  their schedule at invocation end even after a provisional yield; use managed `run()` to
  retain reporting across worker joins and synthesis wakes. A new invocation must request again.

- Managed lead catalogs reserve `progress_updates`; rename a host tool using that name or set
  `progressUpdates: false`. `AgentTeamEvent` and `RuntimeAgentTeamEvent` add `team-progress`;
  exhaustive event switches must handle the new variant. Existing lifecycle APIs are preserved.

- Aborted `spawn_agents` calls return worker addresses with `cancelled: true` instead of throwing
  after admission; inspect the flag and coverage before synthesizing. Standalone `wait_agents` keeps
  its existing throwing cancellation behavior.

- Managed lead catalogs now reserve `spawn_agents` for batch fan-out on both tool surfaces.
  Rename any host-provided tool using that name; host lifecycle APIs remain unchanged.
- Plain lean managed leads now expose `spawn_agent` and `spawn_agents` initially; after successful host/model spawning
  or queued batch admission,
  control tools remain visible for the team lifetime. Set `progressiveToolDisclosure: false` for
  eager schemas and full strategy in the system prompt (including workers).
  Existing team members or a successful spawn in restored lead history also disclose controls.
  Legacy, collaboration, depth-limited leads
  and worker catalogs remain eager. The lazy lead keeps a compact stable prompt; its first model
  spawn result appends detailed coordination guidance once. Default lean schema descriptions are shorter.
- Rename the unreleased benchmark metric `spawnRejected` to `spawnsRejected`. Spawn rejection
  reasons add `aborted` with code `TEAM_SPAWN_ABORTED` for pre-admission cancellation.

- Remove unreleased public `AgentTeam.recordTimeline`/`observeSession` instrumentation methods;
  runtime observation now uses internal helpers. Host consumers use `onEvent`/`subscribe` and typed
  `snapshot(): TeamSnapshot`. Export `TeamSettlementUsage` used by `recordOutcome`.

- `AgentTeamEvent` adds the `team-timeline` variant. Exhaustive event switches must handle it
  (or retain a default case); existing event variants and callbacks remain supported.

- Managed teams default to the lean model surface: `spawn_agent`, `spawn_agents`, `send_input`, `wait_agents`,
  `close_agent`, and explicit paged `get_agent_result`. Set `modelToolSurface: 'legacy'` to retain
  the earlier names/schemas (`list_agents`, `send_message`, `followup_task`, name-based close).
  Host lifecycle, remote delivery and worker-view methods remain available. Lean model tools address
  managed workers and the lead only; remote peers remain host hooks.
- Managed lead guidance defaults to proactive bounded delegation; set `delegationMode: 'explicit'`
  for requested delegation only. Generated workers inherit eligible lead application tools by default.
  Set `inheritLeadTools: false` or `workerSessionOptions.tools: []` to opt out. Explicit worker tools
  replace definition tools; templates/factories retain their own capabilities. Roles only narrow grants.
  Guarded inheritance requires the same interceptor array/approval broker supplied explicitly to workers.
  Undefined scoped session options preserve base policy; inheritance opt-out also clears cloned native
  tools, skills and skill IDs. Explicit templates, factories and worker grants remain host-owned.
- `list_agents` is status-only. Local/remote `wait_agents` joins all selected targets and returns
  bounded new results once per recipient/outcome, shared with push notices. Joining an already settled
  selection returns immediately without repeating evidence. Active joins capture all outcomes published
  during the join, including queued follow-ups. Explicit result pages are repeatable.
- Finished workers auto-release concurrency slots while retaining their addresses and results.
  `close_agent` in lean mode cancels unfinished work by default, unless model cancellation is disabled;
  legacy close still requires `cancelRunning: true`. Reactivated workers must pass slot/write admission.
- Automatic managed `run()` joins through synthesis and rejects scheduled synthesis failures; concurrent
  `run()` calls reject even when auto coordination is disabled. Invocation abort cancels owned work and
  its synthesis wake without disposing the reusable team. Standalone wait cancellation stops only waiting.

### Added

- Managed leads can call the lazily disclosed `progress_updates` tool to request bounded,
  runtime-owned user status reports without extra lead calls or model-history growth.
  Hosts can disable/configure limits with `progressUpdates`, inspect `progressUpdates()`,
  and actively cancel with `stopProgressUpdates()`. All stop paths clear the timeout chain
  and attempt one terminal `team-progress` event. The chat sample renders streamed notices.
  See `docs/team-observability.md`.

- Host turn hooks: `onTurnEnd` may return `{ kind: 'yield' }` to end the turn without a final
  answer (`lastOutcome().yielded` reports it). Session team ports gain optional
  `observeInvocation(sender, signal)` and `filterCatalog(sender, catalog)`. `member-run-end` and
  `member-run-error` events carry the member `response`; `AgentMemberOutcome` adds `status`
  (`completed`/`failed`/`timeout`/`cancelled`) and `structured`.
- `AgentTeamOptions.mailboxOverflow` (`'reject'` default, `'evict-oldest'`) chooses whether a full
  audit mailbox refuses new messages or drops its oldest records. Managed control planes created
  from options default to `'evict-oldest'`, so a long-lived managed team keeps delivering spawn tasks.
- `ManagedAgentTeamOptions.maxRetainedWorkers` (default 256): accepting a spawn above the bound
  removes the oldest idle workers whose current result the lead already received. Their results
  stay readable from the closed-member archive, which keeps the newest 256 closed members.

- Managed lead tool `spawn_agents({ tasks: [{ name?, item_id?, task, context?, role?, writes? }], join? })`
  admits independent tasks into free slots plus a bounded FIFO backlog (`maxQueued`, default twice
  `maxWorkers`, capped at 1024). Queued tasks hold no worker slot or session. Overflow reports free
  slots and queued count; invalid requests fail before setup. Dependencies and peer waits on queued
  siblings are disallowed. `join: true` waits across waves with no polling, returns per-item coverage,
  and shares a 48 KiB aggregate payload budget with warnings/errors and an `omitted` recovery list.
  Nonjoining batches push one compact final coverage account after all items settle. Call aborts
  return worker addresses and release unreturned join claims for push recovery; call/invocation/team
  cancellation drains queued items exactly once (call cancellation only while in flight).
  Host APIs and single spawning remain compatible.
  Shared exported delegation strategy is tool-neutral; batch tool advice lives in managed instructions.
- Multi-agent host guide with migration from 0.1.12 and troubleshooting, plus `pnpm sample:multi-agent`
  for offline delegation and collaboration through a local fake adapter and real SDK tools.
- Typed host team timeline through existing `AgentTeam` `onEvent`/`subscribe` hooks: spawn requests,
  member starts/settlements with canonical usage, worker status, lead yields/wake reasons, notice
  delivery, empty synthesis wakes, budget decisions and committed collaboration board operations.
  Managed teams expose immutable `snapshot()` summaries of member status, timings and usage.
  The benchmark prefers timeline facts and retains its older-SDK fallback. See `docs/team-observability.md`.

- Opt-in `collaboration: true`: revision-CAS task board, compact task discovery, owner/dependency checks,
  bounded peer wakes and automatic ready/blocked notices. The board remains local and in memory.
  Joins share managed settlement barriers; each join has a deadline, with pending/preparing work cancelled
  as one fenced batch on expiry. Idle evidence remains readable. Use an invocation signal for a total cap.
- Export reusable delegation strategy, explicit/proactive modes, role presets and tool depth filtering.
  Hosts supply nesting depth and continue to own tools, authorization, persistence and workspace isolation.
- Autonomous multi-agent benchmark under `test-human/multi-agent-bench/`: six isolated fixture tasks,
  single/team baselines, optional collaboration feature detection, SDK-wide usage metrics,
  deterministic graders, offline CI coverage, and branch comparison reports. No host API changes.

### Changed

- Workspace `write_file`, `edit_file` and agentcode `replace_in_file` now reject invalid
  `.json` content before writing (case-insensitive; empty files are invalid). Valid bytes are
  preserved, including an optional leading UTF-8 BOM. Hosts can set `validateJsonWrites: false`
  on the chat sample tools, agentcode registry or benchmark workspace. The portable core
  `validateJsonFileContent` hook supports custom host tools; see [workspace JSON writes](docs/workspace-json-writes.md).

- Managed lead guidance now weighs worker context/startup/synthesis cost: do small or sequential
  work directly, use one worker for a worthwhile side task or fresh-context check, and fan out for
  many independent items when accuracy or time benefits justify the cost. Once justified, prefer
  more, smaller chunks for careful work within host slot/queue limits. Both spawn
  tools remain available initially; host hooks, schemas, queue limits and settlement delivery are unchanged.

- Round 9 benchmark `forkSpawns`, `freshSpawns` and `contextUnknownSpawns` count accepted spawns
  only on both timeline and older-SDK fallback paths. Rejected or pending requests no longer inflate
  timeline context buckets; attempts, refusals, concurrency and per-member usage retain their semantics.
  Historical timeline context counts may include refused requests; rerun with identical harness bytes
  for comparisons. SDK host APIs and model-facing prompts/tools are unchanged.

- Round 8 benchmark metrics consume schema-v1 `team.onEvent` timeline facts: accepted spawns,
  attempts/refusals, resolved context, active-run concurrency, wasted wakes and finalized usage.
  Per-member/conversation metrics, root-lead call input and source fields match the observability
  contract; older SDKs retain inference fallbacks. Audit team events now live once at `teamEvents`
  instead of `delegation.teamEvents`/`delegation.timelineEvents`. Analysis omits empty merge-gate
  cohorts and writes files only with `--out <file>` (no default input-directory write). Benchmark
  consumers must update audit/report paths; SDK host APIs and model-facing prompts/tools are unchanged.

- Round 7 benchmark protocol V7 adds manifest-pinned `--team-options` passthrough, delegation
  attempts/acceptance/rejections, observed context/concurrency and per-member usage, delegated versus
  non-delegated quality reports, and per-task merge-gate delta/regression summaries. Older SDKs
  ignore unknown knobs; SDK host APIs and default prompts/tools are unchanged. Earlier cohorts remain
  readable by analysis but require rerunning with the same V7 harness for matched comparisons.

- Chat-agents dynamic teams explicitly select lean proactive delegation, keep host-owned worker
  capabilities and cancellation protection, and use fresh reviewer context. Tool labels and
  lifecycle documentation match push results, synthesis joins and automatic slot release.
- Round 6 benchmark protocol V6 adds SDK adapter retries (six attempts, provider retry-after up
  to 60 seconds), a process-wide model-call semaphore (default four), infrastructure classification
  and two fresh-workspace reruns, immutable attempt evidence, and manifest-checked `--resume`.
  Analysis excludes infra-failed cells, warns on insufficient repetitions, and reports retry counts,
  actual wait and raw/active wall time. V1–V5 cohorts require rerunning; SDK host APIs are unchanged.

- Round 5 benchmark protocol V5 calibrates against live Round 4 failures: exact batched `edit_file`
  for all arms/tasks, eight-operation migration files, configurable 1200-second volume job/worker
  budgets, explicit shared-budget prompts, and 72 incident reports with later corrections.
  Early team completion records graded `completed-orphans` with bounded settlement grace and worker
  counts; partial usage retains numeric reported totals flagged `usageIncomplete`. Tool errors include
  names, bounded arguments and real messages. V1–V4 cohorts require rerunning; SDK host APIs are unchanged.

- Round 4 benchmark protocol V4 replaces unsolvable numeric extraction with 24 incident-reading
  reports, adds 60-file module audits and 40-file API migrations, and separates volume, overhead
  and control aggregates. Fixed grading checklists preserve partial credit after cap/error/timeout;
  cached input costs 0.1 token under the default 1.5M aggregate weighted cap. Analysis retains raw
  and weighted metrics plus flagged reported lower bounds. Artifact tasks omit the empty shell;
  migration exposes tests only. V3 cohorts must be rerun for comparisons; SDK host APIs are unchanged.

- Round 3 benchmark protocol V3 uses 24 one-page CSV extraction files with a test-only shell,
  a 400k shared token default and recorded per-task overrides. Collaboration feature flags and
  lean/push-join status notices are recognized. A copy/build/run comparison driver preserves
  identical bench bytes across worktrees. V2 cohorts require rerunning for matched comparisons.

- Multi-agent benchmark defaults to seeded scaled tasks; `--suite smoke` retains the original tiny
  fixtures. All arms share aggregate token/turn/tool caps, with explicit cap-hit metrics. V2 manifests
  include suite, seed, label and limits; V1 benchmark results require rerunning for matched comparisons.
- Benchmark worker reports count as fresh lead evidence, collaboration-board exports map to
  `collaboration: true`, fake coordination follows offered schemas, and Codex credentials use an
  explicit revisioned file store. SDK bundles and Git metadata resolve from the harness repository.
- Benchmark file reads now page at 16 KiB; the isolated runner supports module tests and bounded
  JSON-producing scripts. Review grading executes counterexamples against original handlers.
  No production SDK host API or model prompt changes.

### Fixed

- Managed settlement delivery: a result deferred during a lead turn is delivered even when a queued
  follow-up has already restarted that worker; a cancelled `wait_agents` returns the results it had
  claimed to normal delivery; a rejected lead `run()` cancels its busy model-spawned workers instead
  of leaving them to wake the lead later; closing one worker no longer wakes a yielded lead while
  other work is outstanding; a batch worker closed before its start returned settles as cancelled.
- The runtime agent-team surface projects one sanitized `member-run-end` per run (cancelled runs
  included) and never exposes `team-timeline` facts or member responses.
- Collaboration joins expire before the lead's `onTurnEnd` hook deadline (`hookTimeoutMs`), so the
  recovery note is injected instead of the hook timeout failing the lead.
- A newly ready shared task is offered to one idle member (rotating) once, instead of waking every
  idle member to race one claim; the lead still sees every ready task.
- Progress events emitted from inside an observer are delivered after the current event to every
  observer, and a host stop issued while a schedule is being replaced blocks the replacement.
- Static managed configuration whose lead tools would need the lead's interceptors/approvals now
  fails at construction instead of at the first spawn.
- `safeErrorRecord` caps `Error` and cause type names at 128 characters. JSON write diagnostics
  count lines without splitting the file, keep excerpts on code-point boundaries and accept `null`
  options. `disposeTimeoutMs` documentation now states its real 30-second default.

- `safeErrorRecord` now keeps the `type`/`name`, `message`, `code`, `retryable` and `status`
  data fields of plain failure records (for example tool error results), so tool-call
  operation errors no longer appear as `{ type: 'object', message: '[object Object]' }`.
  Only own data properties are read (accessors are never invoked; Proxy traps are contained),
  `type` must be identifier-like, `message` stays capped at 2,048 characters and `code` at 128.
  Cross-realm `Error` objects (vm contexts, workers) are now recognized as errors.

- Validate chat and agentcode workspace JSON writes/edits against canonical,
  symlink-followed targets, rejecting workspace escapes before creating directories
  or writing files. The benchmark rejects symlink paths instead. Detect terminal
  `/` and `\` separator/dot aliases, Windows trailing dots/spaces and NTFS stream
  suffixes on every host OS. Cap diagnostic
  paths at 200 characters. The benchmark now fails at startup if core dist lacks the
  JSON validation hook; rebuild core before running it against older SDK checkouts.

- Add host `progressUpdates.stallFloorMs` (default 300,000 ms); stall after
  `max(stalledIntervals * intervalMs, stallFloorMs)` without lead/selected-worker activity,
  including a hung lead with no busy workers. `stalled` permits another request in the same
  invocation; `closed` remains blocking. `stop: true` is idempotent after blocking stops.
- Preserve progress duration/report budgets across replacements and restarts in one invocation.
  Raw invocations use unique ownership tokens even when reusing an AbortSignal. Finalization
  clears only its own token; managed admission rejects an already running raw lead before
  touching progress, and immediate lead failures release invocation state and timers.
- Keep managed progress across unsuccessful individual lead turns until managed finalization.

- Bind untargeted progress schedules explicitly to managed `run()` admission/finalization,
  including yielded turns, settlement wakes, later spawn waves and final synthesis. Use the
  managed invocation signal rather than a provisional lead turn's signal.
- Preserve host/protection progress stops for the rest of the invocation: `host`, `aborted`,
  `steered`, `delivery-failed`, `max-duration`, `max-reports`, and `closed` refuse model restarts.
  A new managed invocation can request updates again; requested/replaced/settled stops remain restartable.
- Untargeted `progress_updates` follows current and future managed workers for the owning
  invocation, spanning spawn waves without per-wave scheduling. Quiet lead-only gaps emit no
  worker reports; lead model/tool activity resets the bounded inactivity watchdog. Identical
  untargeted requests keep the schedule and cadence.
  Explicit targets retain their frozen-set settlement behavior.
- Keep `progress_updates` out of every initial lead catalog, including eager, legacy and
  collaboration. Bind schedules to their requesting invocation; observe idle directly even
  before run observation starts, guard late completion callbacks, and clear retained activity
  on disposal. Steering reports `steered` separately from signal cancellation (`aborted`).

- Accepted `spawn_agents` backlog survives the tool call returning and the lead turn ending,
  including partial join timeouts and later tool deadlines. Call abort drains queued items only
  while that call is in flight; invocation/team cancellation remains attached until settlement.
  Partial joins push final coverage when the remaining work settles, and automatic `run()` waits
  for queued waves and synthesis. Coverage notices are attributed to the team runtime.
  Single-spawn capacity errors explain queued batch items' FIFO priority.
- Record `spawn-accepted` only after successful initial dispatch or dependency hold. A setup
  failure emits rejection/failure without acceptance; timeline metrics preserve zero accepted spawns
  and count pre-admission aborts as attempts, so settled attempts equal accepted plus rejected.

- Team observability records all spawn rejection classes with capacity context, slot release/closure,
  lead-return/final-join boundaries, activation sources/senders, and nested team ancestry. Include early
  and inherited child-session model calls, prefer report-bearing settlements, preserve settlement wake
  precedence, and skip unused timeline payload cloning. Consumers must sort facts by sequence per team.
- Preserve benchmark accepted `spawns` and legacy `wastedLeadTurns`; add separate attempts/rejections,
  wasted wakes, per-member usage and per-lead-call input tokens. Partial call timelines fall back to
  observed starts; lead counts are scoped to the root team. Retain lifecycle metadata in audit JSON.
- Pass committed collaboration tasks directly to observers and isolate post-commit observer errors.
  Synthesis budget events use the guard's actual limit and only label real exhaustion.

- Replace periodic hold prompts with runtime-attributed push settlements and event-driven yield/join.
  Preserve lost-wake recovery across idle observers and cancelled flushes; bound synthesis-only retries
  to three without progress. Keep partial cancellation/timeout/failure evidence and structured results.
  Settlement notices batch eight reports, disclose remaining work and fit serialized field budgets;
  `get_agent_result` pages text/structured/error fields without splitting Unicode.
- Keep interrupted held-worker dependency identity until replacement settles; fence pending/preparing
  cancellation before releasing dependencies. Failed setup settles held waits and drains queued wakes.
  Preserve model-input response ownership when concurrent host follow-ups run, and avoid assigning
  a second delivery identity when forwarding the scheduler's terminal observer event.
- Offline benchmark fake adapters recognize lean spawn `target` results as well as legacy addresses.

## 0.1.12 - 2026-10-11

### Added

- Reasoning source labels. `ReasoningBlock.kind` and the `reasoning-delta` stream chunk's `kind` carry `'summary'` or `'content'` when the provider says which; `AgentEvent` and `RuntimeAgentRunEvent` `reasoning-delta` and `assistant-reasoning` carry `reasoningKind` (`'summary' | 'content' | 'unknown'`). The Responses protocol labels `reasoning_summary_text` as `summary` and `reasoning_text` as `content`; Gemini Interactions thought summaries are `summary`; Chat Completions `reasoning_content` is `content`. Anthropic Messages thinking stays unlabelled (`unknown`): nothing in the stream says whether it was summarized. A host deciding what to display can now tell a provider-written summary from raw reasoning instead of treating all reasoning alike. History validation accepts the new field and rejects any other value.
  - **Never guessed.** A block keeps a label only when its whole text has one source. A Responses reasoning item that streamed both summary and raw text, and a block cut off before `block-end` whose deltas disagreed or were partly unlabelled, are left unlabelled (`unknown`). A done Responses item that carries a summary is `summary`, since the block's text is then that summary.
  - **Required on events.** `reasoningKind` is required on the two events, so code that builds them itself (test doubles, wrappers) must supply it. Stored histories without `kind` restore unchanged.
- Web search can return images. `NativeWebSearchTool.searchContentTypes` (`['text']` when unset, or `['text', 'image']`) maps to the Responses `search_content_types`, which Codex accepts. Anthropic Messages and Gemini Interactions reject a search that asks for images instead of silently searching text alone.

### Fixed

- Image generation no longer fails with `HTTP_SSE_LIMIT_EXCEEDED`. A finished image arrives base64-encoded in one SSE event, already past the 1 MiB per-event default for a low-quality 1024px PNG, so every image call through the HTTP providers failed. A call whose tools include `image-generation` now defaults to a 12 MiB per-event bound; a connection's own `maxSseEventChars` still wins, and `maxResponseBytes` still bounds the whole response. The bound stays below the history's default 16 MiB per-entry limit, so one image the transport accepts fits a history entry whole; a larger one fails at the transport with `HTTP_SSE_LIMIT_EXCEEDED`.
- A reply whose generated images together outgrow a history entry no longer fails the turn with `TURN_RUNTIME_ERROR` after the images were paid for. Several images can each pass the transport and still exceed `maxEntryBytes` (or the history's `maxBytes`) together. The history then records the reply without the image bytes, both inside provider image calls and in `image` blocks (each replaced by a commentary note, so the reply is never empty), and the assistant entry's new optional `omittedImages` says how many were left out. The `assistant-message` event still carries every image, for the host to store; replay sends an image call without its result. A reply recorded that way still counts as an image answer. A reply that is too large for any other reason still fails as before.
- A reply that is only a generated image is an answer. A basic turn whose final round produced an image and no text used to end in `EMPTY_FINAL_ANSWER`: terminal recovery and the empty-answer re-prompt both looked for text alone. An image the model generated (a `native-tool-call` image or an `image` block) after the person's last message now counts, including as the forced answer when a budget runs out (`forcedFinalAnswer: true`, with no recovery report after it); deep-mode completion still requires text.
- A generated image is stored once. The Responses `native-tool-call` block used to hold the base64 image twice, in `content` and again in `providerState.result`; `providerState` now omits `result` and replay reads the image back from `content`. Histories recorded earlier still replay from `providerState`.

## 0.1.11 - 2026-10-10

### Added

- OpenAI native `/v1/decisions` integration through `@alvin0/ai-agent-sdk-provider-openai/decisions`, with choice, score and predicate mapping, provider probability evidence, bounded transport and refusal handling. Requires a separate API key from Codex ChatGPT OAuth.
- Optional terminal recovery through `TurnHooks.onTerminalRecovery` and `createTerminalRecoveryMessage`: deliver committed public text and tool results when the run cannot make another model request, while retaining its unsuccessful outcome and honoring explicit cancellation.
- `RequestErrorContext.consecutiveFailures` and `RequestErrorContext.retries`. The loop now reports the outage an `onRequestError` hook is deciding on. `consecutiveFailures` counts failed model requests in a row in this turn, this one included, and any request that succeeds resets it. `retries` counts retries already granted in this turn, across every outage, by whichever hook granted them (the session's own overflow compaction included). A retry the step budget refuses to run is not counted. Hooks no longer have to infer successes from history, which compaction rewrites. Both fields are required: code that builds a `RequestErrorContext` itself (test doubles, wrappers) must supply them.
- `requestRetryHook(options)` from `@alvin0/ai-agent-sdk-core/agent`: an `onRequestError` hook built from a retry policy.
  - **Retry budget.** The policy's `maxRetries` applies per outage, and a request that succeeds restores it. `maxRetriesPerTurn` caps the whole turn so a flapping provider cannot hold it forever. The default cap is three outages' worth, unbounded under an `always` policy.
  - **Backoff and `retry-after`.** Backoff is exponential with jitter. A provider `retry-after` is a floor under the backoff, never a replacement for it, so an overloaded provider answering `retry-after: 1` cannot burn every retry in seconds. A `retry-after` above `backoff.maxDelayMs` fails the request instead of retrying early.
  - **Deadline and waiting.** An optional `deadlineAt` (a number or a function) is a time no wait may run past. The wait ends early on abort and does not keep the process alive.
  - **Never retried.** Failures the loop decided itself (`STEP_REJECTED`, `CHECKPOINT_FAILED`, `INVALID_TOOL_CALL`) are not retried, even under an `always` policy.

### Changed

- **The report reserve now covers what the forced answer actually costs.** It used to be a fixed `finalReportReserveTokens`, which could be smaller than one request: late in a long run every request carries the whole accumulated context. The forced answer then started past the wall, or overshot it alone, and a transient failure or empty reply left no room for its retry or re-prompt. A fully spent run then ended with nothing for the person. The reserve is now the larger of the configured value and two of the costliest requests seen so far, capped at half of `maxTotalTokens`. The forced answer can therefore start earlier in runs whose requests are expensive.
- The finalize window after a forced answer opens only while the token budget can hold one more request of the size the run makes. The answer is already written; it is kept rather than overshooting the wall to confirm it.
- A default per-request output cap (the model's `defaultMaxTokens`, else the runtime default) is now fitted rather than enforced. It is held to the model's `maxOutputTokens`, and it is not sent at all when the context window cannot hold it with input to spare, which leaves the cap to the provider. A caller's explicit `maxTokens` is still refused when it does not fit.
- Compaction reserves the output the request will actually ask for. When no cap is sent, the model's output ceiling stands in, held to half the window.
- All 28 workspace package manifests, root metadata and `SDK_VERSION` move to `0.1.11`; 27 packages are publishable and the private testkit remains unpublished.
- ESLint gates check all handwritten code under `packages/`, including package tests, fixtures and configs, with the existing strict limits.
- Decompose internal session, managed-team, output-budget and sample chat modules by responsibility while preserving their public entrypoints.
- Sample web dependencies pin Next.js `16.3.8` and Sharp `0.35.5`, including the patched libvips binaries and updated exact license review.

### Fixed

- Universal package typechecking accepts Node's runtime timer `unref` without changing the emitted runtime behavior.
- Terminal recovery accounts for accepted steering after the final model answer and catches late lifecycle failures before ending the user-facing run.
- **Catalog window and output defaults (`provider-http`).**
  - A catalog entry with an output ceiling but no context window no longer fails every call with `INVALID_MODEL_INFO` ("no input headroom") when that ceiling is at or above the route's `defaultContextWindow`, for example an operator-entered model with `maxTokens: 128000` on a 128k route. That route fallback is dropped and the window is left to the registry defaults. A model `defaultMaxTokens` that the fallback cannot hold does the same.
  - A route's fallback window yields to a smaller model `maxContextWindow` instead of failing. When the clamped window cannot hold the model's own explicit `defaultMaxTokens`, the model's `maxContextWindow` is used.
  - A legacy catalog `maxTokens` stands in as the per-request default only while it leaves input headroom. Otherwise the route default is used, and only if that fits too; if neither fits, no default is sent.
- When a finalize window ends without confirming, the kept answer now replaces what the window wrote on the visible history instead of being appended after it. Appended, a reader that joins consecutive assistant messages (a chat transcript, for one) showed the window's unconfirmed note and the answer as one reply on reload, while the stream showed the answer alone; the next request also replayed the note. Every answer, tool result and app note the window produced is replaced, so no tool call is left without its result. The durable log keeps everything that was said, and a person's message sent meanwhile stays where it was.
- Compaction no longer runs on every step for a model whose output ceiling is above its operating window (legal below its `maxContextWindow`) and that sends no output cap. Previously the threshold collapsed to one token.
- `withRetry`'s provider-delay handling is shared with the new hook through one internal helper; its behaviour is unchanged.

## 0.1.10 - 2026-10-06

### Added

- `@alvin0/ai-agent-sdk-decision-adapter`: typed choice, score and boolean decisions, a companion runtime with bounded retry/cancellation, reusable tasks, batching and evidence gates. LLM decisions reuse SDK generation adapters through JSON schema or tool output.
- `@alvin0/ai-agent-sdk-provider-typesafe`: native TypeSafe Jev decisions with SDK credentials, provider-attempt accounting and validated probability evidence.
- Agent-tool integration tests, live acceptance runners and document-selection/tool-routing samples for the decision packages.

### Changed

- All 28 workspace package manifests, root metadata and `SDK_VERSION` move to `0.1.10`; 27 packages are publishable and the private testkit remains unpublished.
- CI and Release validate release documentation and human coverage declarations before publication.

### Fixed

- LLM prepared calls enforce a per-attempt deadline even when invoked directly without the companion runtime, and observe late iterator failures without blocking teardown.
- TypeSafe closes each physical attempt once even if a terminal accounting callback throws. Late credentials, admission handles and fetch responses cannot cause dispatch or a second closure after cancellation.
- Decision JSON arrays reject accessors, custom iterators, symbol keys and auxiliary properties before executing caller hooks or silently dropping data.
- Prepared decision calls reject mismatched provider/model targets before dispatch.
- TypeSafe captures per-invocation headers before asynchronous preparation and credentials, preserves them across retries, and rejects reserved headers or unsupported body overrides before network IO.
- Synchronous injected fetch failures become safe, retryable `TRANSPORT` errors instead of leaking raw errors.
- Decision batches preserve caller timeout reasons and compose cancellation signals without shared-listener warnings at high concurrency.
- TypeSafe score legends must match rubric descriptions and level order, including structured descriptions; failed validation still retains valid billed usage.
- Decision results reject inconsistent token totals, reasoning counters and overflowing usage using the core SDK's accounting validator.
- TypeSafe attempt reports retain valid billed usage when decision-answer validation fails.
- Packed decision checks use the shared Windows-safe command runner, exercise paths containing spaces, and verify installed packages on Node, browser and Worker runtimes.
- Decision sample privacy canaries comply with the existing privacy test policy. Runtime-boundary diagnostics use portable paths, and the negative fixture matrix includes both decision packages.
- Both decision live commands declare their coverage and artifacts in the human acceptance ledger.
- Packed MCP server checks use stdin EOF for graceful shutdown on Windows and wait for stderr to drain before inspecting the close report.

## 0.1.9 - 2026-10-06

### Changed

- Deep mode now confirms an answer written with no step left to confirm it. When a step, tool-call, loop-guard or report-reserve budget forces the final answer, or the model answers on its last work step, before `submit_result` was accepted, the turn gets a finalize window of `finalizeSteps` more steps (`TurnBounds.finalizeSteps`, session `runtimeLimits.finalizeSteps`, 0–8; deep mode defaults to `2`, basic mode never opens it, a managed-team lead defaults to `0`). Only `submit_result` runs in the window; every other tool, including budget-exempt ones such as `request_user_input`, team messaging and spill reads, is declined. The window does not open while a person's input is queued. The turn still ends with the reason that opened it; unless the window confirms an answer, the original answer is kept (a note about what is missing never replaces it). This can add up to two model calls to such a deep run, which can now end `completed: true` with `stopReason: 'budget-exhausted'`; `completed` remains the success signal. Set `finalizeSteps: 0` for the previous behavior. `TurnEndContext.canContinue` is unchanged. Low-level `runTurn` callers opt in with `RunTurnOptions.finalize`.
- A request that an `onRequestError` hook retries no longer spends a work step (up to 8 free retries per turn), is no longer kept in history (its half-written text and cut-off call arguments were being continued from or rejected by the provider), and can be retried on the last step. The forced final answer and the structured-output finalizer now go through the same hook. Step numbers in events still increase with every request, and `outcome.steps` counts every request.
- `request_user_input` waits up to `userInputTimeoutMs` (session `runtimeLimits.userInputTimeoutMs`, default `maxToolDurationMs`) instead of being cut off by the turn's tool limit, and a wait that runs out is no longer recorded as the person dismissing the question: the model is told there was no answer and continues on stated assumptions, and the run can still complete. Tools that wait for a person can declare `awaitsPerson: true` to be bounded only by their own `timeoutMs`.
- A spent budget now ends with an answer wherever one can be written. New `TurnBounds.maxTurnDurationMs` (session `runtimeLimits.maxTurnDurationMs`, default `'auto'`) is a wall-clock budget for the turn's work, excluding waits for a person: when it passes, no new tool work starts and the turn answers from the evidence it has (`budget-exhausted` / `time`) instead of a host having to cancel it with nothing. A model round already in flight is not interrupted. `ExhaustedBudget` gains `'time'`; exhaustive switches over it need a case.
- A forced answer that comes back empty, or only as a call to a tool it cannot use, is asked for once more with tools off; if it still has no answer the turn ends as the budget's stop (`budget-exhausted`, empty text) rather than as a run error. A broken provider stream is reported as that stream error, never masked by an invalid call in what it left behind.
- When the finalize window keeps the original answer, that answer is also re-appended as the last assistant message, so the session's `message`, the stream and a reload agree with `text`.
- The `request_user_input` wait limit holds even for a broker that ignores its abort signal; an answer arriving after the limit is ignored.
- `InteractiveUserInputBroker.resolve()` returns `false` and keeps the question open when the response does not answer exactly the questions asked, instead of using the question up on an answer the run then rejects.

### Fixed

- Responses streams preserve usage attached to `response.failed`, so a billed failed finalizer cannot bypass the token budget by retrying.
- Finalizer retries and the retry for an empty forced answer count the latest call's usage before starting another request, so they cannot bypass the hard token budget.
- Cancellation during a forced-answer or structured-output retry hook ends the turn as aborted and records the interruption marker.
- A forced answer that remains empty after its retry reports `forcedFinalAnswer: false`.
- Reasoning-prefix buffering preserves repeated chunk object references and validates its cap before opening a provider stream.
- Workspace build, typecheck and package-test scripts use portable quoting so their package filters also run on Windows instead of silently selecting zero packages.
- Tarball checks invoke npm and Wrangler through their JavaScript entries on Windows, preserving argument boundaries and avoiding executable shim failures.
- Restoring an answer after an unconfirmed finalize window preserves its original app or model provenance, so sanitized answers remain valid in persisted history.
- A user-input broker's promise is observed before publishing the question event, preventing late rejections from becoming unhandled when timeout wins during event backpressure. Abort listeners are removed when the wait ends.
- The turn's time budget excludes only intervals spent solely waiting for a person. Sibling tool work still counts, including work that overlaps a parallel question wait.
- A tool call whose body never ran (declined by a budget, denied by an interceptor or approval, answered from this turn's earlier identical result) no longer voids an accepted `submit_result`. `tool-result` events carry scheduler-owned `declined`, `recovered` and `dispatched: false` flags, which tools cannot set. A submission must still be the only performed call in its own step.
- A forced final answer that also emits a tool call keeps its answer instead of failing the run with `INVALID_TOOL_CALL`, when the stream ended normally and there is answer text: provider-labelled answer text, or unlabelled text written after the call. Unlabelled text before the call is its preamble and stays commentary, so "let me search…" never becomes the answer; such rounds, and rounds whose stream failed, still fail as before.
- The deep self-check gate no longer stops prompting early after retried requests.
- A hook that is waiting out a retry backoff when the run is aborted ends the turn as aborted, with the interruption marker, instead of throwing.
- A failed or interrupted round that produced no text no longer erases an earlier round's text; a forced round with no message no longer reuses earlier narration.
- The Responses serializer drops reasoning items with neither an id nor encrypted content (left by a stream that failed mid-thought), which made every later request in the conversation fail.
- A Responses `response.failed` with no error body (common from Codex under load) names the response id and status in its message.
- The step reminder is no longer sent inside the finalize window.

### Added

- `RuntimeAgentResponse.endReason`: the full terminal `TurnEndReason` behind `stopReason`.
- `withRetry(adapter, { bufferReasoningPrefix })`: keeps an attempt retryable while it has only streamed reasoning, by holding reasoning chunks until the first answer or tool chunk. Off by default.
- `withoutRunReport(event)`: strips the run report from terminal `usage`/`error` runtime events before a host forwards them to a browser or another tenant.
- `BeforeStepContext.workStep`, `phase` and `finalizing`, so host cues tied to the step budget can follow work steps and skip the forced answer and finalize window.

### Documentation

- Provider `retryPolicy` options state that they only classify failures; retries run when the adapter is wrapped with `withRetry`. The model round timeout and provider request/idle timeouts are not effort-aware; hosts running high reasoning effort should raise them together.

### Release scope

- All 26 workspace package manifests, root metadata and `SDK_VERSION` move from `0.1.8` to `0.1.9`; 25 packages are publishable and the private testkit remains unpublished.
- Merging into `main` triggers the guarded Release workflow to publish npm packages after its checks pass.

## 0.1.8 - 2026-10-05

### Fixed

- At the exact-repeat tool limit, the loop can reuse the immediately preceding successful result in the same turn without dispatching the tool again. Each recovered call keeps a distinct history/event pair, a model-visible `duplicate_of` notice, `recovered`/`duplicateOfCallId` result metadata and `sdk.tool.recovered` span attribution.
- Repeat admission applies per call in mixed batches: eligible repeats recover, ineligible repeats decline, and fresh siblings retain normal quota, authorization, concurrency and cancellation checks. Recovered calls spend no dispatch quota. A recovered repeat alongside fresh dispatches no longer forces a premature final answer.
- A round containing only recovered calls can take one ordinary model replan per exact key within existing step, token and tool bounds. A further exact repeat still exhausts the guard. Recovery stays cancellation-safe and cannot cross an intervening call or failure, reuse declined or budget-exempt calls, or reuse results with additional context or turn-completion semantics. Mixed declined rounds and other exhaustion guards retain their stop behavior.
- Terminal embedding provider failures preserve available HTTP status, retry delay and request id through the retry wrapper and `normalizeModelFailure()`. `EmbeddingError.failure` exposes a validated, frozen `ModelFailure` envelope and accepts its optional provider facts through `EmbeddingErrorOptions`; existing embedding errors keep their identity. Retry policy, backoff, inputs and vectors are unchanged.
- The two private Next.js web samples move the catalog pin from `16.3.4` to `16.3.6` to address [GHSA-vcvr-r3jv-pc5j](https://github.com/advisories/GHSA-vcvr-r3jv-pc5j), the `next/og` ImageResponse remote-code-execution advisory. Next.js is a sample dependency and is outside the published SDK runtime dependency graph.

### Release scope

- All 26 workspace package manifests, root metadata and `SDK_VERSION` move from `0.1.7` to `0.1.8`; 25 packages are publishable and the private testkit remains unpublished.
- See [upgrading from 0.1.7](docs/upgrading-from-0.1.7.md) for recovery limits and embedding diagnostics. Merging into `main` triggers the guarded Release workflow.

## 0.1.7 - 2026-09-30

### Fixed

- Managed-team coordination notices and automatic worker reports wake the lead without invalidating an accepted self-check. Explicit agent messages and delegated tasks still invalidate it. Invalidation notices distinguish new input from substantive tool work.
- A successful empty model round clears earlier answer text, so an empty response to steering cannot complete a basic-mode run using the previous answer.
- Live Codex kept-answer tests distinguish the initial answer from the final control reply, avoiding conflicting exact-output instructions while still requiring a real marker response.
- `submit_result` rejects duplicate submissions and batches containing substantive sibling tools. Steering after an accepted submission requires a new self-check.
- The unchanged-answer marker is reserved across all modes, recognized across text blocks, and removed from answers with additional text. Stripped answers stream their remaining text and their message events share the persisted replacement's identity. Terminal errors cannot return a previous raw marker. `assistant-replacement` identifies a kept or corrected draft for live consumers.
- Stop in deep/HIL mode records interruption and closes pending question events. Self-check reminders are not appended when the turn cannot continue.
- Empty model replies and failing tools no longer append empty messages. Basic-mode empty, whitespace-only and reasoning-only replies are incomplete; tools that explicitly conclude a turn retain their completion semantics.
- Queued input is checked against aggregate history capacity before admission. App notices do not create unanswered input, HIL answers invalidate old drafts, and skipped team wakes refresh the member's last outcome.
- Deep mode and delegated agent runs no longer keep a draft after a newer user or agent request. The self-check and following model turn recheck for steering, including input queued during `submit_result`. If a model still sends the unchanged-answer marker, the SDK asks for a full answer and does not record it as a kept answer. Steering received before the draft still allows keeping that draft.

### Added

- `RuntimeAgentSession.hasUnansweredInput()` and `runPending()` expose late input left after a terminal round so applications can schedule recovery.

### Changed

- User or team input left unanswered after the last model round makes the run incomplete, including an `agent-message` delivered at that boundary.

### Release scope

- All 26 workspace package manifests, root metadata, and `SDK_VERSION` move from `0.1.6` to `0.1.7`; 25 packages are publishable and the private testkit remains unpublished.
- Merging into `main` triggers the guarded Release workflow, which publishes npm packages after its checks pass.

## 0.1.6 - 2026-09-29

### Changed

- The Release workflow now creates the `v<version>` GitHub tag at the published source commit after the npm publish step succeeds. Dry runs create no tag; retries and later commits preserve an existing tag.

### Fixed

- `RuntimeAgentSession.inject()` no longer throws `Cannot inject while a runtime session is active` while a run is in flight. Steering reaches the underlying session, which queues it until the in-flight round finishes and delivers it in arrival order. `reset()` and starting a second run mid-run still refuse.
- A person's input sent while the final answer is being written is answered in the same run: the loop delivers it after that answer and runs one more round, instead of leaving it for a later `runPending()` (a run with no steps left still leaves it for `runPending()`). Previously the person saw the steer accepted and never answered. Team deliveries keep their contract: queued behind the answer and processed once by the wake-up. The wake-up now skips a member whose run already answered everything, so a steer and a team message arriving together cost no extra model call (`TeamSessionPort.hasUnansweredInput`, optional; `AgentSession.hasUnansweredInput()`).
- Deep-mode kept answers: the `assistant-text` event of a kept reply described the raw marker message (its text and id). It now carries the stand-in answer, and the live `assistant-message`, `assistant-text` and the history replacement share one message identity.
- Deep mode no longer presents `UNCHANGED_ANSWER_MARKER` as a completed answer when there is no earlier answer in the run to keep (a model can imitate an earlier run's accept). The marker is not streamed; the model is asked once for the answer itself, and a repeat ends the run with an empty, incomplete result.
- A confirming reply that is cut off (aborted, errored, out of tokens) while its text is still only the start of the marker no longer streams that fragment or replaces the earlier answer with it; the earlier answer stands and the run reports the interruption as incomplete.
- A confirming reply from a reasoning model (reasoning block plus the marker) is recognised as the marker; previously the extra block made it stream to the user. Its reasoning is still emitted, now under the stand-in message id.
- A failed history write while replacing a deep-mode marker now fails the run instead of reporting completion with a result that disagrees with persisted history.

### Release scope

- Behavioral changes are in `@alvin0/ai-agent-sdk-core`. All 26 workspace package manifests, root metadata, and `SDK_VERSION` remain at `0.1.6` for this release. The private testkit remains unpublished.

## 0.1.5 - 2026-09-29

### Added

- Added opt-in context optimization through `createContextOptimizer`: repeated tool observations can be packed behind a retrieval locator, and host-verified completed milestones can be projected after archival and a positive savings check. Raw history remains intact.
- Added `createModelEvidenceReducer`, `reduceEvidence`, and `diagnosticLineNumbers` for exact-line log reduction with host-supplied status/evidence validation and full-output fallback.
- Added experimental program tools through session-level `experimentalPrograms`, `experimentalNestedToolPort`, and tool-level `experimentalOutputSchema`. Child calls use the existing policy, approval, checkpoint, cancellation, and shared tool-budget boundaries; `parentCallId` identifies them to interceptors and checkpoints.
- Added `defineActionFusion` for an exclusive sequence of host-selected tools without an intermediate model round. Applications supply argument mappings and success predicates; completed mutations are not rolled back when later validation fails.
- Added managed-team options `autoLeadCoordination`, `workerTeamTools`, and `requireWorkerText`, plus `beforeStep` request-only projection through `StepDecision.messages`.

### Changed

- Agent `commentary` now defaults to `auto`, leaving narration style to caller instructions and the model. Set `commentary: 'concise'` to retain the previous default.
- Managed-team prompts describe lifecycle and delivery semantics; application instructions now own planning, delegation, and synthesis strategy. Automatic lead coordination remains enabled by default.
- Clean worker completion with empty text is now accepted by default; set `requireWorkerText: true` to preserve the previous validation rule. `workerTimeoutMs` measures active execution rather than time queued for dependencies or setup.
- Managed-worker `writes` must be workspace-relative and cannot escape the workspace. `maxDependencyReportBytes` must be at least 4; its default remains 8 KiB.
- Mid-round `session.inject()` input is queued until the round boundary. Its immediate receipt is provisional rather than an eventual persisted history sequence; snapshots preserve queued input without changing the v1 schema.
- See the [upgrade guide](docs/upgrading-from-0.1.4.md) for compatibility notes. Existing import routes and ordinary agent/tool/session calls remain available; the new optimization and program APIs require explicit application configuration.

### Fixed

- Fixed deep/deep-human-in-loop modes rewriting an already-complete answer after an accepted `submit_result` self-check finds nothing to add. The accept instruction now tells the model it may reply with the new `UNCHANGED_ANSWER_MARKER` (exported from `@alvin0/ai-agent-sdk-core/agent`) when its earlier answer still stands; `runAgent` recovers that earlier text for the run's outcome and, via a history `replace` entry, for anyone re-reading the stored history afterward. A model that does have something to add or correct still writes the answer in full, exactly as before.
- Kept-answer control replies no longer leak into assistant text streams; terminal events and `onTurnEnd` hooks receive the restored answer. Premature control replies cannot overwrite the retained draft.
- Steering queued during a failed model checkpoint is delivered before recovery hooks and the retry request, including steering injected by the retry's `beforeStep` hook.
- Task memory now explicitly treats retained objectives as background when newer user instructions conflict, preventing the original objective from overriding steering or later requests.
- Credential writers briefly retry Windows delete-pending lock errors so concurrent commits retain revision-conflict semantics; persistent permission errors still surface promptly.
- Managed dependencies retain producer identity across closure/address reuse, write claims survive running follow-ups and bounded close, and incomplete A2A responses are recorded as failed. Full dependency evidence remains retrievable after preview truncation.
- Hook timeout cancellation is forwarded to callback signals. Interrupted turns record context for the next request; expired tool-output locators direct callers to existing receipts/current state before repeating an operation.
- Made regression tests and the core packed runtime matrix portable across Windows and current Node versions; Python analyzer parity remains mandatory in CI.

### Release scope

- All 26 workspace package manifests, root metadata, and `SDK_VERSION` move from `0.1.4` to `0.1.5`; 25 packages are publishable and the private testkit remains unpublished.
- Publication follows the guarded Release workflow after merge to `main`; a prepared version is not proof of npm availability.

## 0.1.4 - 2026-09-19

### Added

- OpenAI now supports both Responses and Chat Completions, including per-model wire routing and compatibility controls for third-party gateways.
- Added provider-native prompt caching: stable OpenAI cache keys, Anthropic `cache_control` breakpoints with optional TTL, gateway fallback, and normalized Gemini implicit-cache usage.
- OpenAI, Anthropic, and Gemini now support custom display names, paths, queries, request-body overrides/transforms, contextual headers, and agent-level `providerOptions`; HTTP providers also expose exact `responseLogger` diagnostics.
- Agents can override `contextWindow` and `inputModalities`, while runtimes can define shared model defaults.

### Changed

- **Breaking:** reasoning effort is now agent-level, provider-owned pass-through. Per-invocation effort, SDK validation/defaulting, and `defaultEffort` were removed; Anthropic defaults to `output_config.effort`, with legacy thinking budgets opt-in.
- Removed hard-coded vendor model policies. Unknown models use a 200,000-token context and permissive text/image/document input; output limits are omitted unless configured, except where a protocol requires one.

### Fixed

- Fixed media rejection for uncatalogued models, invalid cross-protocol reasoning formats, and standalone Anthropic/Gemini package typechecking.

### Release scope

- All 26 workspace package manifests, root metadata, and `SDK_VERSION` move from `0.1.3` to `0.1.4`; 25 packages are publishable and the private testkit remains unpublished.

## 0.1.3 - 2026-09-15

### Added

- Added `@alvin0/ai-agent-sdk-sandbox`, a Universal package holding the sandbox contract: the file-effect mode vocabulary, per-call policy resolution, the ordered writable-root algebra both enforcement layers share, exec classification, minted escalation approvals, and the rules that keep a broken sandbox from reading as a denied command.
- Added `@alvin0/ai-agent-sdk-sandbox-node`, the Node enforcement half: bubblewrap and Seatbelt process confinement, an in-process path fence, credential-safe spawn options, process teardown, resource supervision, backend probing, and a dependency doctor.
- Added network reach as a policy axis of its own (`deny`, `loopback`, `allow-all`), enforced by a network namespace on Linux and `(deny network*)` on macOS, and reported separately from the file mode.
- Added `classifyExec`, which reads what a command does — including inside a shell string, a pipeline, or a chain — and maps it to `allow`, `allow-scoped`, `ask-approval`, or `deny` before any enforcement runs.
- Added a read allow-list baseline (`baseline: 'deny'`) enforced by the fence, `openConfinedWrite`/`writeConfinedFile` for check-and-open in a single step, and `superviseConfined` for sampled wall-clock, memory, process, and CPU limits.
- Added English and Vietnamese sandbox documentation, an agent-skill reference, a differential policy fuzzer, and a cross-platform acceptance suite with its own CI workflow.

### Changed

- Documented how the sandbox composes with the agent loop: a `ToolInterceptor` turns a classification into `allow`/`deny`/`ask`, the session's approval broker answers `ask`, the interceptor mints the escalation once a person has answered, and the tool body resolves the policy and confines or fences. Covered in the sandbox guide (English and Vietnamese), the package README, and the agent skill.

### Compatibility

- Both sandbox packages are new at `0.1.3` and change no existing API. Neither depends on `@alvin0/ai-agent-sdk-core`, so they are opt-in and add no dependency to an application that does not install them.
- `SandboxMode` governs file effects only. Network and resources are separate policy fields, and `confine()` reports `full`, `partial`, or `fence-only` enforcement rather than implying it.
- A policy request may only narrow authority. Widening requires an approval minted by `approveSandboxEscalation`, which is spent on first use unless given `scope: 'session'`; parsed JSON is refused.
- There is no Win32 confinement backend: `confine()` fails closed with `SANDBOX_UNAVAILABLE` on Windows, while the in-process fence still applies on every platform.
- Resource limits are sampled, not quota-enforced; a hostile swap of a directory component defeats a check-then-write, and `confine()` refuses `baseline: 'deny'` rather than pretending to enforce it. Each limit is documented where it is measured.

### Release scope

- All 26 workspace SDK packages, root metadata, and `SDK_VERSION` move from `0.1.2` to `0.1.3` to satisfy the existing lockstep release workflow. The private testkit remains unpublished.
- `@alvin0/ai-agent-sdk-sandbox` and `@alvin0/ai-agent-sdk-sandbox-node` are published for the first time at `0.1.3`. Every other package receives the lockstep version update with no behavioral change.

## 0.1.2 - 2026-09-13

### Added

- OpenAI, Anthropic, and Gemini generation adapters/plugins now accept custom endpoint `headers` as a record or synchronous resolver, and `allowInsecureHttp` for explicitly trusted local gateways.
- OpenAI and Gemini embedding adapters/plugins now accept custom headers. Prepared embedding calls retain one header snapshot across all batches.
- Added `getCodexTokens(store, options)` for store-backed token reads with optional automatic refresh, and `getCopilotToken(store, options)` for API-token acquisition with an application-owned cache and explicit invalidation. Both helpers are also re-exported by their Node auth entry points.
- Added a working SQLite credential-store example with tenant scoping, atomic revision checks, and tests for database persistence, refresh, and runtime integration.
- Added English and Vietnamese guidance for compatible gateways and database-owned credentials.

### Fixed

- Preserve the stored Codex account identity when a refresh response omits `id_token`.
- Reject malformed Codex refresh payloads and empty or non-string token fields before committing credentials.
- Honor cancellation while waiting for database reads or a custom Copilot token cache, including hooks that ignore their signal; observe late promise rejections after cancellation.
- Reject empty tenant scopes and unknown provider values in the SQLite example.

### Compatibility

- Custom headers preserve case-insensitive ownership checks: reserved authentication, protocol, transport, and SDK headers cannot be silently overwritten. Credentials remain configured through the provider's auth options.
- Gateway compatibility still requires the matching wire protocol: Responses for OpenAI generation, Messages for Anthropic, and Interactions for Gemini.
- Filesystem storage remains only a Node-wrapper default. Database stores use the existing `read`/`commit` contract; Copilot API-token caching can use custom `acquire`/`invalidate` hooks.
- Codex refresh tokens rotate. Applications must coordinate concurrent refreshers across workers with an account-level lock or shared auth service; revision checks alone do not serialize OAuth requests.

### Release scope

- All 24 workspace SDK packages, root metadata, and `SDK_VERSION` move from `0.1.1` to `0.1.2` to satisfy the existing lockstep release workflow. The private testkit remains unpublished.
- Behavioral/API changes are in `provider-http`, `provider-openai`, `provider-anthropic`, `provider-gemini`, `provider-codex`, `provider-copilot`, and `auth-node`; core also updates SDK version attribution. Other packages receive the lockstep version update.

## 0.1.1 - 2026-09-13

### Added

- Added document input support across the core message contract and the Anthropic Messages, Gemini Interactions, OpenAI Responses, OpenAI Chat Completions, and Codex provider paths, with strict validation and projection rules.
- Added the public embedding API and composition runtime, including model catalogs, request validation, batching, limits, retries, caching, usage accounting, lifecycle observations, and provider conformance tests.
- Added OpenAI and Gemini embedding adapters, including configurable model capabilities and compatibility identities.
- Added `@alvin0/ai-agent-sdk-provider-copilot` with GitHub device-flow authentication, token persistence, model discovery, generation, embeddings, and Node CLI support.
- Added `@alvin0/ai-agent-sdk-protocol-openai-chat-completions` with serialization and streaming translation for text, tools, terminal states, truncation, and usage.
- Added per-invocation model overrides for agent runs.

### Changed

- Reworked `@alvin0/ai-agent-sdk-provider-http` around shared connection, session, JSON, and streaming transport primitives with bounded redirects, timeouts, abort handling, media-type validation, and credential-safe observations.
- Extended provider and testkit contracts to cover embedding and Copilot conformance, generation-oracle fixtures, and SSE/JSON transport equivalence.
- Updated the approved Anthropic SSE oracle for cumulative `usage-progress` snapshots and made main-branch releases gated, lockstep-checked, and safe to retry when a package version is already present on npm.
- Improved provider documentation and model limit guidance in English and Vietnamese.

### Release scope

- All workspace SDK packages move from `0.1.0` to `0.1.1` so the lockstep release workflow can publish a complete, internally compatible package set.
- `@alvin0/ai-agent-sdk-provider-copilot` and `@alvin0/ai-agent-sdk-protocol-openai-chat-completions` are published for the first time at `0.1.1`.
- `@alvin0/ai-agent-sdk-testkit` remains private but carries the same workspace version.

## 0.1.0 - 2026-09-09

- Initial public release of the capability-based AI Agent SDK packages.
