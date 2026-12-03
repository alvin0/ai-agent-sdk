# Signed-in provider and integration checks

These runs use the project's local provider sessions, synthetic prompts and locally controlled
tools. Backends were checked in installed packages. For live runs, assertions compare tool
arguments, receipts, terminal state and accounting. For replay, the implementations receive
the same recorded bytes.

## Codex

The signed-in Responses endpoint served `gpt-6-luna`. In the dependent-tool case, a local
tool multiplied 17 by 19 and returned an opaque receipt. A second tool accepted that receipt
and added 41. The archived TypeScript SDK, Native and WASM each completed three HTTP 200
model requests, emitted two paired tool calls and results, and produced `RESULT=364` with
authoritative usage. Mid-request steering also produced the revised answer in both the
returned result and persisted history on the archived SDK and Native.
[Provider tests](../tests/integration/codex.spec.ts)

On the final installed packages, the dependent-tool, stdio MCP and sandboxed A2A runs each
passed on both Native and WASM. The six runs issued 20 real Codex requests. All 20 returned
HTTP 200. Each backend used three requests for the dependent-tool chain, four for MCP
cancellation and recovery, and three for A2A delegation. The final eight SDK archives and
matching macOS arm64 addon also recorded calls into the selected Rust implementation. All
three scenarios entered Core's turn driver and the Responses stream. On each backend the MCP
scenario made five generation checks and one catalog plan. The A2A scenario made four stream
admissions, one result selection and three sandbox grant plans. The dependent tool run recorded
1,014 authoritative tokens on Native and 1,018 on WASM. The separate responses were evaluated
by their exact tool receipts and result.
[MCP fixture](../test-human/live-ecosystem/mcp.mjs) · [A2A fixture](../test-human/live-ecosystem/a2a.mjs)

| Live scenario | Evidence |
| --- | --- |
| Run invariants | Accounting, cancellation and session reuse, tool pairing, validated structured output, concurrent session isolation, close during a stream, and trace closure. The compaction case checks that a completed checkpoint replaced the exact input sequence, retained the two facts in its summary, and supported a later answer. [Integration suite](../tests/integration/sdk-invariants-live.spec.ts) |
| Steering and team follow-up | All six medium-effort scenarios passed across 17 real model requests. These covered final-round steering, deep draft reuse, steering during confirmation, team follow-up with and without simultaneous steering, and abort followed by reuse. [Steering suite](../tests/integration/session-steering-efforts-live.spec.ts) |
| MCP | A real local stdio server priced an order and signed the result with an opaque receipt. The model returned the exact attestation and total of 404. A separate cancellation reached the server's AbortSignal. The same connection completed a fresh three-round recovery run with a new receipt. [MCP packages](../packages/mcp-node/src/index.ts) |
| A2A and sandbox | The model discovered a local A2A worker and delegated a synthetic invoice through the team's public tools. The worker streamed its result over HTTP JSON-RPC and used a local macOS Seatbelt sandbox. The lead returned the exact receipt and total of 1,320 cents. A separate local `CancelTask` test observed the worker signal and the terminal canceled state in the RPC response and SSE stream. [A2A integration](../packages/a2a/src/index.ts) · [Sandbox host](../packages/sandbox-node/src/index.ts) |

Four synthetic provider requests returned HTTP 200 during capture setup. The fourth supplied
the 11,409 bytes and 12 SSE events used for the two-tool replay. Its arguments included
Vietnamese, Japanese, a decomposed accent, an emoji and escaped punctuation. Each of the three
backends replayed six cases through the public provider adapter. This covered one-byte reads,
uneven fragments, a late frame after finish, early EOF and abort during a pending read. Tool IDs
and arguments matched, early EOF produced `STREAM_CLOSED`, and abort canceled the body once.
The full-stream chunk digest was
`53bb2399c8b54b28b052686bcc34328d5e0c9ffbcd0da37b826b0c54513a3ece` on all three.
[Responses stream](../packages/protocol-responses/src/translate.ts)

The public Codex adapter was also given an interrupted function-call stream over a local test
transport. After the visible prefix, it surfaced `STREAM_CLOSED` without retrying or running
the partial tool call. Starting a new turn explicitly sent the paired interruption back to the
model. The completed replacement call executed once and the new turn recorded authoritative
usage. The archived SDK, Native and WASM produced the same results.
[Interrupted function-call regression](../tests/unit/codex-interrupted-stream.spec.ts)

## GitHub Copilot

Token exchange and the model catalog returned HTTP 200. A generation request for
`gpt-6-luna` reached `/responses` and returned HTTP 400 `model_not_supported`, surfaced as
`INVALID_REQUEST` before the first delta. The archived SDK and Native agreed. The default API
host and the host issued to this session returned the same refusal. The catalog marked that
model enabled and hid it from the model picker. Explicit probes of `gpt-6.1-sol`, Claude
Haiku 4.5 and 5.5, and Gemini 3.8 Flash also returned a model refusal. A subsequent catalog
check accounted for all 48 rows, including 43 chat models, three embedding models and two
decision models. A single request for the enabled `kimi-k3-base` on `/chat/completions`
also returned HTTP 400. The generation test reports this as a failure. Successful Copilot
generation and tool execution on this account remain unverified.
[Copilot generation suite](../tests/integration/copilot-generation.spec.ts) · [Endpoint router](../packages/provider-copilot/src/router.ts)

The shipping workspace repeated the token exchange, catalog check and one `gpt-6-luna`
generation request. The two account checks passed. The Responses request again returned
HTTP 400, before any generated text. The two Chat Completions tests were outside this rerun.

The Copilot plugin registers a model adapter. Its embedding catalog entries do not install
an embedding adapter in the SDK. Resolving `text-embedding-3-small` via
`runtime.embeddingModel` returned `EMBEDDING_ADAPTER_MISSING` before any network request or
credential read. The existing raw endpoint probe tests HTTP support. Public `embedMany`
usage, vector and cache parity were tested with an SDK embedding adapter in the offline suite.
[Plugin registration](../packages/provider-copilot/src/index.ts) · [Endpoint probe](../tests/integration/copilot-embedding.spec.ts) · [SDK embedding regressions](../tests/unit/embedding/usage-policy.spec.ts)

## Reproducing the signed-in SDK suites

Use an existing project-local Codex login. The following integration runs use the real endpoint.

```sh
pnpm exec vitest run --config vitest.integration.config.ts tests/integration/sdk-invariants-live.spec.ts
SDK_SESSION_LIVE_MODEL=gpt-6-luna SDK_SESSION_LIVE_EFFORTS=medium pnpm exec vitest run --config vitest.integration.config.ts tests/integration/session-steering-efforts-live.spec.ts
pnpm exec vitest run --config vitest.integration.config.ts tests/integration/codex.spec.ts -t 'streams two dependent local tools'
```

After building the workspace, these commands exercise the local integrations through the same
signed-in provider. The A2A command includes an OS sandbox check on supported hosts.
Pass `--no-sandbox` to exercise the HTTP delegation on a host without that backend.

```sh
node test-human/live-ecosystem/mcp.mjs
node test-human/live-ecosystem/a2a.mjs
```
