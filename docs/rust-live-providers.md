# Signed-in provider and integration checks

These runs use the project's local provider sessions. Most use synthetic prompts and locally
controlled tools. The live research scenarios also read public websites. For live runs,
assertions compare tool arguments, receipts, terminal state and accounting. For replay, the
implementations receive the same recorded bytes.

## SDK 0.1.19 refinement baselines

The same Codex integration assertions ran against the original TypeScript SDK at `65bdc1d` and
the starting Native SDK at `2cc2176`. Both passed 15 of 15 tests with `gpt-6-luna`. The cases
cover the dependent tool chain, aborted transfers, structured output, compaction, accounting,
and session isolation. The original TypeScript run used the matching policy-compliant fixtures
from `2cc2176` with the `65bdc1d` package builds. The TypeScript MCP and A2A live fixtures also
passed on macOS arm64. MCP recovered the same stdio connection after cancellation and returned
the exact total of 404. A2A returned the exact receipt and total of 1,320 cents over loopback
HTTP and SSE with Seatbelt enforcement.
[Codex integration](../tests/integration/codex.spec.ts) · [Run invariants](../tests/integration/sdk-invariants-live.spec.ts)

The starting Native SDK passed all four raw Copilot embedding cases and both token-exchange
and catalog checks. Its `gpt-6-luna` Responses request returned `INVALID_REQUEST` with HTTP 400
and the provider message “The requested model is not supported.” The two Chat Completions
cases skipped because the catalog supplied no compatible endpoint declaration for that model.
Refined Native, verified with Core ABI 4, matched these Copilot results and passed all 15 Codex
assertions again. Each Native run recorded 21 passes, one provider refusal, and two skips across
the four integration files.
[Copilot generation](../tests/integration/copilot-generation.spec.ts) · [Raw embeddings](../tests/integration/copilot-embedding.spec.ts)

The sealed npm install also passed all 15 Codex assertions under Node with the `worker`
condition. The installed Core resolved its `dist-web` entry and reported the WASM backend
before dispatch. The sealed install passed the MCP and A2A fixtures under both Node entry
selections, with the same exact receipts, totals, MCP cancellation and recovery, and Seatbelt
enforcement recorded on TypeScript. Under `worker`, Core, MCP, and Sandbox resolved their web
entries, and A2A retained its Node entry.
[MCP fixture](../test-human/live-ecosystem/mcp.mjs) · [A2A fixture](../test-human/live-ecosystem/a2a.mjs)

The follow-up turn and history changes were verified in a fresh npm consumer against all 33
archive hashes. The consumer selected Core ABI 4 under Node and selected the WASM web entry
under the `worker` condition. Both selections passed the same 15 live Codex checks with
`gpt-6-luna`. The wider provider matrix below records the earlier run.
[Follow-up Native log](/tmp/sdk-refine-evidence/followup/live-native.log) ·
[Follow-up WASM log](/tmp/sdk-refine-evidence/followup/live-wasm.log)

The final stream seal repeated the same 15 checks on each backend with `gpt-6-luna` in a fresh
npm install. Both passed. The installed assembler matched the final archive by SHA-256.
[Final Native log](/tmp/sdk-refine-evidence/final-stream/live-native.log) ·
[Final WASM log](/tmp/sdk-refine-evidence/final-stream/live-wasm.log) ·
[Installed assembler digest](/tmp/sdk-refine-evidence/final-stream/live-assembler.sha256)

The decision routing sample passed `split-deadlines` with all route and plan
choices correct on starting and refined Native. The document selection sample passed
`current-policy` on both. Each sample used one case and the same Codex model.
[Decision routing](../samples/decision-tool-routing/benchmark.mts) · [Document selection](../samples/decision-document-selection/run.mts)

The live Code Mode `FILTER-1` pilot passed its Code Mode-only arm with 2,267 billed tokens on
starting Native and 2,277 on refined Native. In the direct-tools arm, the starting run used
12,624 billed tokens and failed the expected-answer check. The refined run stopped after 14,330
billed tokens when the next request could no longer fit the same 50,000-token reservation ceiling.
The refined Code Mode-only result came from a separate run. This single-case pilot provides
functional evidence for Code Mode and leaves the direct-tools comparison incomplete.
[Code Mode benchmark](../test-human/benchmarks/code-mode/README.md)

Starting Native also passed 20 live steering and lifecycle hook cases. The six medium-effort
steering scenarios issued 17 HTTP 200 generation requests on both starting and refined Native.
One hook case skipped because a second model was required for a model switch. The first refined
run recorded 19 passes and a handler-policy failure after the provider requested both tools twice.
That case passed on rerun. The full hook rerun failed a different assertion after the provider
requested the missing-file read twice with distinct call IDs, once at step 1 and once at step 2.
Original TypeScript and a starting Native rerun reproduced this failure under the same model
and prompt. Both full Native reruns counted 12 passes, one failure, and one skip.
[Hook suite](../tests/integration/hooks-live.spec.ts)

The live worker-budget test expects a three-step final outcome. With `gpt-6-luna` both medium
repeats on original TypeScript, starting Native, and refined Native ended with five steps. The
forced finalizer, worker report, evidence, and lead answer assertions passed in all six medium
repeats. The step assertion remains in place. The refined medium-effort follow-up case passed.
The refined medium-effort chat sample run passed five cases covering catalog verification, three
synthetic team tasks, and a live market workflow. The market checks cover agent delivery and
research activity. The sample's market claims require independent review.
[Steering tests](../tests/integration/session-steering-efforts-live.spec.ts) · [Worker budget tests](../tests/integration/team-budget-live.spec.ts)

The bounded live Edge research run used Chromium, strict local workerd, and the project's Codex
relay. It passed 13 of 17 checks. The relay recorded three HTTP 200 responses, and the worker
produced 328 SSE events with one terminal event and authoritative usage for all three calls. The
browser rendered progress for three native searches and 13 successful reads across four domains.
The run closed without unsettled work or credential disclosure. This run used a profile of 14
turns, 18 tool calls, and a 64,000-token budget. It failed the four provenance audit and final
report checks, with zero audits and zero final report characters. The accounting report recorded
84,683 tokens across the three completed model calls. The unchanged harness also
raised `human artifact recorder is already finished` when a Wrangler stderr callback arrived
after the summary was sealed. The full Foundry research profile was outside this run.
[Live Edge harness](../test-human/edge-chat/live/cli.ts)

Nine suites collected 36 skipped cases while official OpenAI, Gemini, TypeSafe, and the protocol
gateway credentials were unset. The Codex document-input, invocation model override, chat sample
model selection, and codex2claudecode gateway suites specify older OpenAI generation models and
were left out of the live refinement runs.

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
