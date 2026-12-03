# ai-agent-sdk

A provider-neutral TypeScript SDK for building AI agents. One message model, one
streaming protocol, one error taxonomy — across the Anthropic Messages API, the
OpenAI Responses API, and the ChatGPT-backed Codex endpoint.

Generation is streaming-only by design: there is no separate non-streaming path that could drift
from the streaming one. When you want a single value, you await the assembled
message.

## Setup

For the 0.1.19 release, read the [release notes](CHANGELOG.md).
For migration to 0.1.19, read [upgrading to 0.1.19](docs/upgrading-to-0.1.19.md).
For the managed-team API, read the [multi-agent guide](docs/multi-agent.md)
and run the [offline delegation and collaboration example](samples/multi-agent-offline/README.md)
with `pnpm sample:multi-agent`.
For the 0.1.10 decision runtime release, read the [release notes](CHANGELOG.md).
For the 0.1.9 release, read the [release notes](CHANGELOG.md).
For the 0.1.8 release, read [upgrading from 0.1.7](docs/upgrading-from-0.1.7.md).
For 0.1.7 completion and steering changes, see [upgrading from 0.1.6](docs/upgrading-from-0.1.6.md).

Project examples and real OpenAI generation/decision calls use `gpt-6-luna` as
the minimum and default model. Select it or a newer model explicitly; do not
fall back to older OpenAI models. See [project instructions](AGENTS.md).
For changes introduced after 0.1.4, read the
[upgrade guide](docs/upgrading-from-0.1.4.md) and
[context optimization guide](docs/context-optimization.md). Existing agent/tool
APIs remain available; narration defaults and managed-team validation have
changed, and the new optimization/program helpers are opt-in.

For repository development:

```bash
pnpm install --frozen-lockfile
pnpm workspace:build
pnpm build:cli
```

Maintainers building the native and WebAssembly distributions can follow the
[Rust build and runtime guide](docs/rust-core.md). The
[compatibility baseline and benchmarks](docs/rust-baseline.md) use SDK 0.1.18 as the reference.

Workspace tooling and Node capability packages require Node 22.12 or newer.

The workspace has 31 publishable packages under the `@alvin0` scope, built and signed
from CI with SLSA provenance, plus a private testkit. Merging into `main` triggers
the guarded Release workflow to publish npm packages after its checks pass.

Choose the smallest runtime closure you need:

```bash
# Edge/Worker harness with a remote provider and acknowledged HTTPS telemetry
pnpm add @alvin0/ai-agent-sdk-core @alvin0/ai-agent-sdk-provider-openai \
  @alvin0/ai-agent-sdk-observability-fetch

# Browser harness with IndexedDB crash recovery
pnpm add @alvin0/ai-agent-sdk-core @alvin0/ai-agent-sdk-provider-openai \
  @alvin0/ai-agent-sdk-observability-browser

# Node coding harness: choose only the capabilities it uses
pnpm add @alvin0/ai-agent-sdk-core @alvin0/ai-agent-sdk-auth-node @alvin0/ai-agent-sdk-provider-codex \
  @alvin0/ai-agent-sdk-mcp-node @alvin0/ai-agent-sdk-observability-node \
  @alvin0/ai-agent-sdk-skill-filesystem \
  @alvin0/ai-agent-sdk-sandbox @alvin0/ai-agent-sdk-sandbox-node
```

All three profiles share the same Universal core and agent loop. Importing a Node
capability elevates only that application's reachable graph; it does not swap in a
different harness implementation. Applications import the scoped core and exact
capability packages directly.

## Agent skill

[![skills.sh](https://skills.sh/b/alvin0/ai-agent-sdk)](https://skills.sh/alvin0/ai-agent-sdk/ai-agent-sdk)

Install the repository's `ai-agent-sdk` skill into the current project:

```bash
npx skills add https://github.com/alvin0/ai-agent-sdk --skill ai-agent-sdk
```

Add `--global` to share it across projects. Pull the latest version later with:

```bash
npx skills update ai-agent-sdk
```

## Quick start

```ts
import {
  BlockAssembler,
  ModelRegistry,
  createTextMessage,
} from '@alvin0/ai-agent-sdk-core'
import { envCredential } from '@alvin0/ai-agent-sdk-auth-node/env'
import { openAiAdapter } from '@alvin0/ai-agent-sdk-provider-openai'

const registry = new ModelRegistry()
registry.registerAdapter(['openai'], openAiAdapter({
  apiKey: envCredential('OPENAI_API_KEY'),
}))

const assembler = new BlockAssembler()
for await (const chunk of registry.stream({
  provider: 'openai',
  model: 'gpt-6-luna',
  system: 'Be concise.',
  messages: [createTextMessage('Explain a Merkle tree in one sentence.')],
})) {
  if (chunk.type === 'text-delta') process.stdout.write(chunk.text)
  assembler.push(chunk)
}

const reply = assembler.message({ kind: 'model', provider: 'openai', model: 'gpt-6-luna' })
console.log(assembler.usage, assembler.finish)
```

`model` is required and has no default. Provider lineups turn over faster than
this package's release cadence, so any built-in default would eventually name a
retired model.

## Providers

OpenAI, Anthropic, and Gemini adapters/plugins accept `baseUrl`, an advisory
`models` catalog, custom `fetch`, and `headers` as a string record or synchronous
function returning a string record. OpenAI and Gemini embedding adapters/plugins
accept the same header option. Dynamic headers are captured once per operation;
embedding batches within a prepared logical call share that snapshot.

```ts
import { openAiEmbeddingPlugin } from '@alvin0/ai-agent-sdk-provider-openai'

const embeddings = openAiEmbeddingPlugin({
  apiKey: 'gateway-key', // or a CredentialSource
  baseUrl: 'https://gateway.example/v1',
  headers: () => ({ 'x-tenant': currentTenantId }),
  models: [{ id: 'custom-embedding', compatibilityIdentity: 'gateway:custom-embedding' }],
})
```

Header names are case-insensitive. Collisions fail instead of overwriting existing
headers. Supply credentials through `apiKey`; authentication headers and transport
headers (including `content-type`, `accept`, and SDK attribution) are reserved.
Use `organization`/`project` for OpenAI account headers and `version`/`beta` for
Anthropic protocol headers. Static header records are copied; dynamic resolvers
must return the headers for the current operation. Trusted local HTTP gateways
require explicit `allowInsecureHttp: true`.

Compatibility means the same wire protocol: OpenAI generation uses Responses
(`/responses`), Anthropic uses Messages (`/v1/messages`), and Gemini generation
uses Interactions (`/interactions`). A gateway offering only OpenAI Chat
Completions or Gemini `generateContent` cannot use those generation plugins
unchanged. OpenAI embeddings use `/embeddings`; Gemini embeddings use
`models/{model}:batchEmbedContents`. Arbitrary model IDs are accepted, but the
endpoint must support the selected protocol and capabilities.

| Entry point | Endpoint | Credential |
| --- | --- | --- |
| `@alvin0/ai-agent-sdk-provider-anthropic` | Messages API | injected `apiKey` |
| `@alvin0/ai-agent-sdk-provider-openai` | Responses API | injected `apiKey` |
| `@alvin0/ai-agent-sdk-provider-codex` | ChatGPT-backed Codex | injected `CodexAuthStore` |
| `@alvin0/ai-agent-sdk-auth-node/codex` | ChatGPT-backed Codex on Node | project-local device-code login |

`openai` and `codex` share one Responses implementation (`packages/protocol-responses/`)
and differ only by a small dialect record — base URL, auth, and which optional
fields the endpoint accepts.

### Codex: project-local login

For server applications, Codex and Copilot can use database-backed credentials
through `authStore: defineCredentialStore({ read, commit, ... })`; filesystem
storage is only the Node wrapper default. Use `getCodexTokens(store)` to read
and refresh when needed, `refreshCodexTokens(store)` for explicit refresh, and
`getCopilotToken(store, { tokenCache })` for Copilot API-token acquisition.
The same stores work with device login and provider plugins. See the
[database credential example](samples/credential-database/README.md) for a tested
SQLite store, tenant scoping, revision-safe commits, and custom token-cache hooks.

```bash
pnpm exec ai-agent-sdk-codex-login             # sign in
pnpm exec ai-agent-sdk-codex-login --status    # local account/status details
```

Tokens land in `.providers/.codex/auth.json` (git-ignored), **not** in the Codex
CLI's `~/.codex/auth.json`. This isolation is deliberate: OAuth refresh tokens are
single-use and rotate on every refresh, so two programs sharing one credential
file will eventually race — the second to refresh replays a spent token and the
user is silently logged out of their real Codex CLI.

```ts
import { codexAdapter } from '@alvin0/ai-agent-sdk-auth-node/codex'

registry.registerAdapter(['codex'], codexAdapter())
const models = await registry.listModels('codex')   // discovered from the account
```

The Codex adapter discovers its catalog from the endpoint, because the available
models depend on the account's plan. Note that this endpoint serves the Codex CLI
and identifies its client with an `originator` header; the adapter defaults to the
CLI's value so requests are accepted. Use your own account, and prefer `openai`
for production.

### Exact provider request logs

For normal production diagnosis, prefer the structured Universal observation bus.
It records model calls, physical provider attempts, usage coverage, retries,
credential/catalog operations, safe errors, and correlated application logs while
defaulting to `content: 'none'`:

```ts
import { ModelRegistry } from '@alvin0/ai-agent-sdk-core'
import {
  MemoryObservationExporter,
  createObservability,
} from '@alvin0/ai-agent-sdk-core/observability'

const exporter = new MemoryObservationExporter() // test/local inspection only
const observation = createObservability({
  exporters: [{ exporter, requirement: 'best-effort', boundary: 'none' }],
})
const observedRegistry = new ModelRegistry({ observation })

observation.logger({ fields: { component: 'checkout-agent' } })
  .info('agent initialized')
await observation.flush()
```

Missing token usage remains `missing`/`partial`, never a fabricated zero. OAuth
tokens, API keys, cookies, account details, headers outside a positive allowlist,
and prompt/completion content are excluded by default. Memory delivery never
claims durability; reliable/audit modes require a durable exporter package.

The exact wire logger below is a separate high-risk diagnostic bridge because its
body contains prompts and tool results.

Enable the Node-only logger when debugging the wire payload sent to a provider:

```ts
import { createDailyJsonlRequestLogger } from '@alvin0/ai-agent-sdk-observability-node/diagnostic'
import { codexAdapter } from '@alvin0/ai-agent-sdk-provider-codex'

registry.registerAdapter(['codex'], codexAdapter({
  requestLogger: createDailyJsonlRequestLogger({
    content: 'full',
    allowWireBodies: true,
  }),
}))
```

Requests append to a private unique file under `.providers/<provider>/wire/`. Credentials,
cookies, and account ids are redacted; request bodies are not, because prompts and
tool results are the point of this diagnostic. `.providers/` is git-ignored but
should still be treated as sensitive local data. The human harness leaves this
disabled unless `--logs` is passed explicitly.

## Retry

Retry is a decorator, and it only retries failures that occur **before the first
chunk reaches the consumer** — replaying delivered tokens would duplicate output.

```ts
import { withRetry } from '@alvin0/ai-agent-sdk-core'

registry.registerAdapter(['openai'], withRetry(openAiAdapter({
  apiKey: envCredential('OPENAI_API_KEY'),
}), {
  policy: { mode: 'normal', maxRetries: 3 },
  onRetry: attempt => console.warn(`retry ${attempt.attempt}: ${attempt.failure.code}`),
}))
```

Adapters assign a stable `code` at the wire boundary; policy decides which codes
are eligible. `AUTH`, `INVALID_REQUEST`, `QUOTA`, and `CONTEXT_WINDOW_EXCEEDED` are
excluded by default because they fail identically on every attempt.
The opt-in `mode: 'always'` is accepted only when the request carries an
`AbortSignal`; normal agent turns provide one through their model deadline, while
direct callers must supply their own cancellation boundary.

## Failover across accounts and providers

Retry cannot help when the failure is the account itself: an expired or revoked
login, an exhausted usage limit, a provider outage. `failoverProviderPlugin`
serves one route from several provider plugins in priority order — more Codex or
Copilot logins, an API-key provider, or a mix — so such a failure moves the call
to the next member instead of stopping the system.

```ts
import { createAgentRuntime, failoverProviderPlugin } from '@alvin0/ai-agent-sdk-core'
import { codexNodeProviderPlugin } from '@alvin0/ai-agent-sdk-auth-node/codex'
import { copilotNodeProviderPlugin } from '@alvin0/ai-agent-sdk-auth-node/copilot'
import { envCredential } from '@alvin0/ai-agent-sdk-auth-node/env'
import { openAiPlugin } from '@alvin0/ai-agent-sdk-provider-openai'

const runtime = await createAgentRuntime({ providers: [failoverProviderPlugin({
  id: 'llm',
  defaultModel: 'gpt-6-luna',
  members: [
    { plugin: codexNodeProviderPlugin({ id: 'codex-main' }) },
    // Signed in with `ai-agent-sdk-codex-login --browser --account backup`.
    { plugin: codexNodeProviderPlugin({ id: 'codex-backup', account: 'backup' }) },
    { plugin: copilotNodeProviderPlugin({ id: 'copilot' }) },
    { plugin: openAiPlugin({ id: 'openai', apiKey: envCredential('OPENAI_API_KEY') }) },
  ],
  onFailover: event => console.warn(`${event.from} -> ${event.to ?? 'none'}: ${event.failure.code}`),
})] })
```

Agents select the `llm` route; member routes stay private. A call moves on only
while nothing but provisional usage has been streamed (as with retry), and on
every failure except cancellation, `INVALID_REQUEST` and `CONTEXT_WINDOW_EXCEEDED`
(override with `shouldFailover`). The failed member is skipped by later calls for
a cooldown (`FAILOVER_POLICY`: credentials 5 min, quota 15 min or the provider's
`retry-after`, rate limit 30 s or `retry-after`, anything else 10 s; override with
`cooldownMs`), and calls return to the first member once its cooldown ends. When
every member is cooling down a call still tries them, soonest-recovering first.
A member can ask for its own model id with `model`; members should serve
equivalent models, since a call keeps the request it was built for (tools,
context and output limits come from the first member prepared). If a later member
rejects that request (`INVALID_REQUEST`, `CONTEXT_WINDOW_EXCEEDED`), it is skipped
without a cooldown and the earlier failure is reported. Replay state, such as a
provider's encrypted reasoning, goes back only to the member that produced it;
other members get the history without it, as does every member for history
recorded before the route was a failover route. Member ids (`id`, else the
route, else the plugin id) must be distinct: they key the replay state. Member `setup` must be synchronous, and
middleware a member installs with `use` applies to the whole runtime. For a manual
registry, `withFailover([{ adapter, provider }, …])` is the adapter-level form.

## Architecture

```text
packages/core                         Universal runtime, agent, observability, contracts, and registry
packages/provider-http                shared Fetch/SSE transport
packages/protocol-*                   reusable wire protocols
packages/provider-*                   explicit provider plugins
packages/observability-*              runtime-specific exporters and bridges
packages/auth-node, mcp-node          explicit Node elevation
packages/hooks-node                   command and HTTP lifecycle hooks (Claude Code wire protocol)
packages/code-mode, code-mode-quickjs experimental code mode and its QuickJS/WASM executor
```

Two structural rules carry most of the weight:

- **Adapters are the only layer that knows a wire format.** Everything above
  speaks the neutral vocabulary in `core/`.
- **`stream()` lives in the base class, not in providers.** A provider supplies
  four things — `connect`, `endpointPath`, `buildBody`, `translate` — and cannot
  accidentally ship its own fetch loop that forgets attribution headers,
  mishandles abort, or invents error codes.

See [provider model limits](web-documents/en/09-providers/index.md) to configure context
windows and output budgets per model when setting up a provider.

See [the package architecture](web-documents/en/11-internals/package-topology.md) and
[`@alvin0/ai-agent-sdk-provider-http`](packages/provider-http/README.md) for the adapter
pipeline, ownership rules, and provider extension boundary.

## Tool loop

Lifecycle hooks support in-process handlers and Node command or HTTP handlers
loaded from JSON settings. See the [lifecycle hooks guide](docs/hooks.md) and
the [21-event wire protocol](packages/hooks-node/README.md#wire-protocol).

Experimental code mode lets the model write one program that calls granted tools
as `tools.name(args)`; child calls still pass policy, approval and interceptors.
See [`@alvin0/ai-agent-sdk-code-mode`](packages/code-mode/README.md) and
[`@alvin0/ai-agent-sdk-code-mode-quickjs`](packages/code-mode-quickjs/README.md).

The agent layer includes immutable history, staged tool dispatch, bounded parallel
scheduling, approvals, durability checkpoints, forced-final answers, and a
backpressured event stream:

### Agent definitions (recommended)

Most applications should declare a reusable agent once, then create one session
per conversation. The session owns history, so callers do not have to assemble a
new `runAgent()` options object for every user turn:

```ts
import { defineAgent, defineTool } from '@alvin0/ai-agent-sdk-core'

const multiply = defineTool({
  name: 'multiply',
  description: 'Multiply two numbers.',
  parameters: {
    type: 'object',
    properties: { a: { type: 'number' }, b: { type: 'number' } },
    required: ['a', 'b'],
  },
  parse: value => value as { a: number; b: number },
  execute: ({ a, b }) => ({ product: a * b }),
})

export const calculator = defineAgent({
  id: 'calculator',
  name: 'Calculator',
  instructions: 'Use the available tools and explain the result briefly.',
  provider: 'openai',
  model: 'gpt-6-luna',
  tools: [multiply],
})

const session = calculator.createSession({ registry })
const response = await session.run('What is 21 * 2?')
console.log(response.text)

// The same session remembers prior turns.
await session.run('Now multiply that by 10.')
```

Omitted effort stays omitted. The low-level `defineAgent()` still retains a
legacy Codex model default; explicitly select `gpt-6-luna` or a newer chosen model
for project examples and live calls. Use `session.stream()` instead of `session.run()` when a GUI
needs live commentary, reasoning summaries, tool nodes, image deltas, and trace
events. See [Creating an Agent](web-documents/en/02-agents/creating-an-agent.md) for modes,
native tools, variants, and session ownership.

For vision or long-running sessions, opt in to image retention on the session:
`imageRetention: { keepLatest: 2, persist: 'drop-pruned' }` bounds each model request and
removes aged-out image bytes from snapshots. The default is unchanged when this option is
omitted. See [image retention and diagnostics](docs/image-retention-and-diagnostics.md) for
custom placeholders, counters, skill-catalog diagnostics, and tool-error rendering.

Agents can also own progressively disclosed skills. Web applications declare
portable in-memory skills with `defineSkill()` or a custom `defineSkillProvider()`;
Node CLIs discover `SKILL.md` folders through the separate
`@alvin0/ai-agent-sdk-skill-filesystem` entry point. Reusable definitions may declare a
strict `skillIds` allowlist over session-provided request/workflow sources without
pre-activating those skills. See the
[skills section](web-documents/en/04-skills/index.md)
for both setups and the discovery rules.

Definitions also enable long-task continuity by default: the original user
objective is pinned outside compactable history, and older context is replaced
with a structured handoff checkpoint near the model's context limit. See
[Memory](web-documents/en/05-memory/index.md).

Long-lived agents can exchange attributed messages through an `AgentTeam`.
Quiet local messages add context without waking an idle agent; wake-up messages
are queued behind an active turn and guaranteed a follow-up turn.
`createManagedAgentTeam()` gives a lead `spawn_agent` and `close_agent` for
Codex-style dynamic delegation: spawning starts a worker and returns without
waiting, the worker reports its result back to the lead, and `wait_agents`
pauses for one within a bounded timeout. `createDefinedAgentTeam()` connects
stable pre-defined agents and sessions. Both expose the same roster, which can link
remote peers using the official
[`@a2a-js/sdk`](https://github.com/a2aproject/a2a-js), with Agent Card discovery,
JSON-RPC/HTTP+JSON, streaming task results, and retained A2A contexts. A
`DefinedAgent` can also be exposed through the official server request handler.
Attached models receive bound `list_agents`, `send_message`, `followup_task`, and
`wait_agents` tools by default. Production controls are capability-oriented:
hosts choose ownership, auth, endpoint, storage, and tool policies while the SDK
provides quotas, TTL, cancellation, sanitized errors, and lifecycle hooks. See
[Agent-to-Agent](web-documents/en/08-a2a/index.md).

The SDK can also consume remote MCP tools or expose SDK tools and defined agents
as an MCP API. MCP stays in optional `mcp-client`, `mcp-server`, and Node-only
`mcp-node` entry points so web/workflow users do not inherit CLI dependencies.
See [MCP](web-documents/en/07-mcp/index.md) and run `npm run human:mcp` for a credential-free
protocol round trip.

### Low-level loop

Use `runTurn()` when the application needs to own history and every execution
boundary directly:

```ts
import { History, ToolRegistry, defineTool, createTextMessage, runTurn } from '@alvin0/ai-agent-sdk-core/agent'

const history = new History()
history.append({ kind: 'user', message: createTextMessage('What is 21 * 2?') })

const tools = new ToolRegistry()
tools.register(defineTool({
  name: 'multiply',
  description: 'Multiply two numbers.',
  parameters: { type: 'object' },
  parse: value => value as { a: number; b: number },
  execute: ({ a, b }) => ({ product: a * b }),
  isConcurrencySafe: () => true,
}))

for await (const event of runTurn({
  registry,
  config: { provider: 'openai', model: 'gpt-6-luna' },
  history,
  tools,
  commentary: 'concise',
  trace: { agentId: 'calculator', agentName: 'Calculator' },
})) {
  if (event.type === 'assistant-reasoning') console.log('[reasoning]', event.text)
  if (event.type === 'assistant-text' && event.phase === 'commentary') console.log('[progress]', event.text)
  if (event.type === 'assistant-text' && event.phase === 'final-answer') console.log('[answer]', event.text)
  if (event.type === 'turn-end') console.log(event.outcome)
}
```

For a ready-made execution policy, use `runAgent()` above `runTurn`:

```ts
import { createUserInputBroker, runAgent } from '@alvin0/ai-agent-sdk-core'

const userInput = createUserInputBroker()

for await (const event of runAgent({
  mode: 'deep-human-in-loop', // also: 'basic' or 'deep'
  registry,
  config: { provider: 'codex', model: 'gpt-6-luna' }, // effort stays omitted
  history,
  tools,
  userInput,
  maxTurns: 8,
})) {
  if (event.type === 'user-input-request') {
    // Later, resume by the exact provider call id. Answers may select a suggested
    // option or contain free-form feedback.
    const response = await askInGui(event.request)
    userInput.resolve(event.request.requestId, response)
  }
  if (event.type === 'agent-end') console.log(event.outcome)
}
```

`basic` uses tools within the configured turn budget. `deep` keeps comparing tool
evidence with the objective until its structural `submit_result` self-check is
accepted. `deep-human-in-loop` adds the blocking `request_user_input` boundary;
the event carries 2-3 suggested choices and always permits a free-form answer.

The loop is safe for unattended SDK use by default: 16 model steps, 64 dispatched
tools, per-call/model byte and time limits, exact-repeat detection, short
multi-step cycle detection, consecutive-error cutoff, and a 500,000 aggregate
reported-token ceiling. Exhaustion normally reserves one tool-disabled final
answer; token exhaustion stops immediately so the safety budget cannot spend
itself explaining that it was reached. These are SDK policies, not tenancy,
billing, or deployment-control-plane features, and every threshold is host
configurable.

Progress narration defaults to `commentary: 'auto'`, leaving communication style
to the caller's instructions and the model. `commentary: 'concise'` opts into short, user-visible progress narration
before tools and after results. This is deliberately separate from reasoning:
`assistant-reasoning` contains only reasoning summary/content the provider actually
emitted, while `assistant-text` is public text classified as `commentary` or
`final-answer`. Its `timing` is one of `before-tools`, `after-tools`,
`between-tools`, or `standalone`, and its tool-call id arrays make GUI linking
direct rather than heuristic. Use `commentary: 'auto'` to leave narration to the
model, or `'off'` to request only the final answer.

Every model and tool event carries `traceId`, `spanId`, and `parentSpanId` through
its `trace` field. Explicit `span-start` / `span-end` events use W3C-sized ids and
`buildTraceTree()` projects them into an immutable Foundry-style process tree for
GUI call graphs. Tool call ids remain correlation ids; parallel calls to the same
tool always receive distinct span ids.

### Reasoning, native tools, and images

Reasoning effort is part of the neutral call config, while provider-executed tools
are passed separately from host functions so the scheduler never tries to execute
them:

```ts
import { ReasoningEffortId, runAgent } from '@alvin0/ai-agent-sdk-core'

for await (const event of runAgent({
  mode: 'basic',
  registry,
  history,
  // Omit config for a legacy Codex model with no effort preference; configure gpt-6-luna explicitly, or override it:
  config: { provider: 'openai', model: 'gpt-6-luna', reasoningEffort: ReasoningEffortId('medium') },
  nativeTools: [
    { type: 'native', name: 'web-search', allowedDomains: ['openai.com'] },
    { type: 'native', name: 'image-generation', format: 'webp', partialImages: 2 },
  ],
})) {
  if (event.type === 'image-delta') renderPreview(event.data, event.mediaType)
  if (event.type === 'assistant-native-tool') renderTraceNode(event.call.id, event.call.name)
}
```

Adapters may declare combined context capacity, default/hard output limits,
reasoning efforts, modalities, and supported native tools. `ModelRegistry`
validates and snapshots those capabilities for every adapter, applies model
defaults, rejects impossible output/native-tool selections before dispatch, and
projects image input for explicitly text-only models. Automatic compaction also
reserves the selected model's output headroom rather than filling the entire
combined context window.

Image input uses the same `ImageBlock` in user messages: URL and base64 sources are
portable; Responses also accepts `{ kind: 'file', fileId }` and
`detail: 'original'`. Generated images arrive progressively through `image-delta`
and authoritatively in the final `native-tool-call.content`. Responses supports
native web search and image generation. Anthropic maps native web search, preserves
its encrypted result/citation replay state, and reports unsupported native image
generation or file-id image input as typed `INVALID_REQUEST` errors.

See [Tool Execution](web-documents/en/03-tools/tool-execution.md) for the architecture,
bounds, checkpoint contract, and design rationale.

For manual acceptance against a real provider, use the interactive commands in
[`test-human/README.md`](test-human/README.md). They cover basic/deep/HIL modes,
host tools, native web search, image input/output, request logs, and terminal-based
human decisions.

### Typed decision models

Use the optional [`decision-adapter`](packages/decision-adapter/README.md) companion
runtime for choosing among options, ordinal scoring and boolean decisions.
[`provider-typesafe`](packages/provider-typesafe/README.md) connects TypeSafe Jev
without treating it as a chat model. Native probabilities and their provenance
remain visible to host routing code; thresholds and actions stay with the host.

Bind reusable rubrics with `createDecisionTask`, evaluate independent records with
bounded `evaluateBatch`, and use `gateChoice`/`gateBoolean` for explicit abstention.
See [use cases and setup](packages/decision-adapter/USE_CASES.md) for routing,
guardrails, RAG reranking, extraction, multi-account setup and staged workflows.
Native OpenAI Decisions is available through `openAiDecisionPlugin` from
`@alvin0/ai-agent-sdk-provider-openai/decisions`, including provider probability
evidence. See the [native provider setup](packages/provider-openai/README.md#native-decisions-api).
`llmDecisionPlugin` wraps existing OpenAI, Anthropic and Gemini adapters for the
same tasks using JSON Schema or function calling; see [LLM setup](packages/decision-adapter/README.md#openai-anthropic-and-gemini-decisions).

The [decision tool-routing sample](samples/decision-tool-routing/README.md) uses
decision models to select tools and supply-recovery plans, then OpenAI
`gpt-6-luna` to generate an evidence-based memo. Run `pnpm sample:decision-tools`
for a paired TypeSafe/OpenAI selector benchmark with deterministic constraint
grading, per-call traces, latency, token usage and generated reports. Select
`--arms typesafe,openai-native` to compare native decision providers. The runner
prefers `OPENAI_API_KEY` and uses a project-local Codex login when the key is absent.

The [document-selection sample](samples/decision-document-selection/README.md)
filters access and effective dates, selects evidence for each part of a question,
then uses OpenAI `gpt-6-luna` to answer with exact source quotes. Run
`pnpm sample:decision-documents --providers openai`; it includes historical
policies, missing evidence, maintenance exclusions and a Vietnamese query.

```ts
import { createDecisionRuntime, choiceQuestion } from '@alvin0/ai-agent-sdk-decision-adapter'
import { typesafePlugin } from '@alvin0/ai-agent-sdk-provider-typesafe'
import { envCredential } from '@alvin0/ai-agent-sdk-auth-node/env'

const decisions = createDecisionRuntime({
  providers: [typesafePlugin({ apiKey: envCredential('TYPESAFE_API_KEY') })],
})
try {
  const result = await decisions.decisionModel({
    provider: 'typesafe', model: 'jev-latest',
  }).evaluate({
    state: 'Please refund my duplicate invoice',
    questions: {
      department: choiceQuestion('Which department should handle this?', {
        billing: 'Invoices and refunds', support: 'Technical issues',
      }),
    },
  })
  console.log(result.answers.department.choice)
} finally {
  await decisions.close()
}
```

`pnpm human:decision` runs English/Vietnamese live acceptance using
`TYPESAFE_API_KEY` from `.env` after building the packages.

### Adding a provider

For any endpoint speaking a protocol this package already implements, adding it is
configuration — no new file, no new folder, no edit to this package:

```ts
import { openAiResponsesProtocol } from '@alvin0/ai-agent-sdk-protocol-responses'
import { createHttpProvider } from '@alvin0/ai-agent-sdk-provider-http'
import { envCredential } from '@alvin0/ai-agent-sdk-auth-node/env'

registry.registerAdapter(['openrouter'], createHttpProvider({
  displayName: 'OpenRouter',
  protocol: openAiResponsesProtocol,
  baseUrl: 'https://openrouter.ai/api/v1',
  auth: { kind: 'bearer', token: envCredential('OPENROUTER_API_KEY') },
}))
```

`auth: { kind: 'dynamic' }` covers OAuth, so even a refreshing credential needs no
subclass — the built-in `codex` provider is itself only config.

Subclass `HttpModelAdapter` only when connection facts cannot be expressed as data
(request signing over the body, such as AWS SigV4). Decision table and a new-protocol
walkthrough in [`@alvin0/ai-agent-sdk-provider-http`](packages/provider-http/README.md).

## Scripts

| Script | Purpose |
| --- | --- |
| `pnpm lint` | ESLint maintainability limits, package graph, and runtime boundaries |
| `pnpm lint:code` | ESLint for all handwritten code under `packages/`, including tests, fixtures, and configs; see [code quality limits](web-documents/en/14-project/contributing.md#code-quality-limits) |
| `pnpm lint:source` | Focus on SDK source in `packages/*/src`, with the same strict limits |
| `pnpm test:lint` | Verify lint rules reject oversized and complex code |
| `pnpm test:unit` | root unit suite (fast, no network) |
| `pnpm test:contract` | frozen compatibility and runtime-identity contracts |
| `pnpm test:packages` | every package-owned suite |
| `pnpm test:pack` | publint, ATTW, and all tarball/runtime fixtures |
| `pnpm test:integration` | live provider calls; needs credentials and may cost tokens |
| `pnpm workspace:typecheck` | typecheck all publishable packages in graph order |
| `pnpm workspace:build` | build all package-owned bundles and declarations |

Integration tests are a separate run because they cost tokens and are slow enough
that mixing them in would discourage running the fast suite.

## License

MIT

## Author

alvin0 - chaulamdinhai — [chaulamdinhai@gmail.com](mailto:chaulamdinhai@gmail.com)
