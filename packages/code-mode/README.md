# @alvin0/ai-agent-sdk-code-mode

**Experimental.** Names and behaviour may change in any release.

Code mode lets a model write one short JavaScript program that calls several tools, filters or joins their results, and returns only what it needs. Only the program's result enters the model's context, so paging, filtering and aggregation stop costing one model round per tool call.

This package holds the parts that do not depend on a runtime:

- `CodeModeExecutor`, the contract an isolated sandbox implements.
- `createCodeModeTool`, the tool the model calls with `{ code }`.

It never evaluates code itself. Use an executor package such as [`@alvin0/ai-agent-sdk-code-mode-quickjs`](../code-mode-quickjs/README.md).

Runtime: **Universal**. No `node:` builtins; the executor decides where code runs.

```bash
pnpm add @alvin0/ai-agent-sdk-core @alvin0/ai-agent-sdk-code-mode @alvin0/ai-agent-sdk-code-mode-quickjs
```

## Use it

```ts
import { createAgentRuntime } from '@alvin0/ai-agent-sdk-core'
import { codeMode } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'

const runtime = await createAgentRuntime({
  providers, experimentalCodeMode: codeMode({ executor: createQuickJsCodeExecutor() }),
})
const agent = runtime.agent({
  id: 'analyst', model, instructions, tools: [listRows, listOwners],
  experimentalCodeMode: { allow: ['list_rows', 'list_owners'], maxCalls: 50 },
})
const session = agent.createSession({ experimentalCodeMode: { allow: ['list_rows'], maxCalls: 10 } })
```

Runtime configuration supplies an executor. Each agent opts in with `true` or an object.
The default grant includes agent and session tools and their tool sources. Skill and team tools stay with the model.
Granted tools default to `code-only` exposure. Use `both` to expose them directly as well.
Narrowing a session grant keeps every agent-level `code-only` tool hidden from direct calls, including tools selected by source.
Setting `experimentalCodeMode: false` restores the normal tool catalog and retracts earlier code declarations on resume.
The SDK reserves `submit_result` and `request_user_input` as program names. A grant may explicitly include `request_user_input`. The model submits `submit_result` directly. Naming it in `allow` raises `TypeError`.
The SDK checks a forced `toolChoice` before each model request. Naming a hidden tool raises `TypeError`.
Native tools stay available to the model. Naming a configured native tool in `allow` raises `TypeError`.

Mix literal names and tool source IDs in either grant API. Each program snapshots the current names. Each user-supplied `allow` accepts up to 64 entries. Inherited defaults can be larger. A program refuses to start with `PROGRAM_GRANT_TOO_LARGE` when more than 256 existing tools resolve.

```ts
const ops = runtime.agent({
  id: 'ops', model, instructions, toolSources: [githubMcp],
  experimentalCodeMode: { allow: [{ source: 'github' }], exposure: 'code-only' },
})
```

Use `await tools.list_rows(args)` with the default call style and `tools.list_rows(args)` with a synchronous executor.
Bracket notation supports names such as `tools['search-issue']`. Each model round receives TypeScript declarations for the
effective grant. `renderCodeModeTypes(catalog, { callStyle, maxBytes })` defaults to `'await'` and 24 KiB. Pass `types: false` to the tool to disable the declarations.

For low-level control, register `createCodeModeTool({ executor, name })` alongside your tools and supply
`experimentalPrograms: [{ tool: name, allow, maxCalls }]` on the session. This seam defaults to `both`.

When a granted child concludes the turn, the program can finish processing its result. The scheduler
records the outer program result in history and ends the turn before another model request.

A successful program returns `{ result, toolsUsed, logs? }`. A failed program is a failed tool call with the error
`code`; its message is followed by one JSON line with `toolsUsed` and any `logs`, so the model can debug it.
Usage records count calls and failures for up to 126 distinct granted names.
Aggregate rows omit `name` and use `bucket: "other-granted"` or `bucket: "not-granted"`. When logs overflow, `logsDropped` reports entries and UTF-8 bytes.
Core applies its usual output budget and `read_tool_output` spill store to the rendered response.

## When to enable

Enable code mode per agent, only for work that pages, filters, joins or aggregates many tool results. On small tasks it costs more tokens than calling tools directly.

Measured with one live model configuration (`gpt-6-luna`, medium effort) against pre-registered gates. Token figures are uncached input plus output per correct task. Development evidence: [`docs/evaluations/code-mode-development-2026-12-03`](../../docs/evaluations/code-mode-development-2026-12-03/report.md). Held-out evidence: [`docs/evaluations/code-mode-held-out-2026-12-03`](../../docs/evaluations/code-mode-held-out-2026-12-03/report.md).

| Workload | Result vs off | Recommendation |
|---|---|---|
| Filter, join, paginate, multi-source (S1) | Correct 74% → 100%; tokens −79% (`code-only`), −77% (`both`); p95 −39% | `code-only` |
| Single lookups (S2) | Same correctness; tokens +18% (`code-only`), +52% (`both`) | Leave off |
| 48 MCP tools behind one grant (S3-MCP) | Same correctness; uncached tokens +86%, tokens including cache −44%; vs `both`, −24% (gate needs −30%) | Enable per agent only when prompt caching is not available or the catalog is large |
| Mixed small tasks, held-out (S3, 26 families) | Same correctness (0pp, CI −3.9..+4.6pp); tokens +28%; p50 +345 ms | Enable per agent, not globally |
| Write safety (S4) | 0 unauthorized effects in 18 attempts | Keep the child write policy |
| Sequential lookups latency (S5) | p50 +20% (gate threshold 30%) | Parallel children (CM-8) stay deferred |

Limits: one model configuration, author-visible cohort for development, no USD conversion, prompt caching depends on the provider.

## What the host still owns

Every tool call made from code goes through the same admission, policy, approval, checkpoint, interceptor and post-policy stages as a call the model makes directly. Child calls:

- spend the turn's `maxToolCalls` budget;
- never enter the model-visible history;
- carry `parentCallId` (the outer code call) on the context that interceptors receive.

To block mutating tools inside code, deny them in an interceptor `before` hook when `parentCallId` is set.
With `code-only`, a granted tool denied inside code is unreachable. Prefer leaving mutating tools out of
`allow`. To grant one in code while preserving direct calls, use `exposure: 'both'`.

## Limits

| Limit | Default | Meaning |
|---|---|---|
| `wallMs` | 60 000 | Maximum 2 147 483 647 ms. Wall-clock time for one run, including child execution, excluding approval and user-input waits |
| `cpuMs` | 5 000 | Guest CPU time; waiting for the host does not count. Maximum 2 147 483 647 ms |
| `memoryBytes` | 16 MiB | Guest heap (not a total process limit) |
| `maxSourceBytes` | 32 KiB | Largest accepted source |
| `maxLogBytes` | 16 KiB | Total console payload (empty entries cost one byte of capacity) |
| `maxResultBytes` | 16 KiB | Largest JSON result returned to the model |

Every limit must be a positive safe integer. Invalid values throw when the tool is created.

## Writing an executor

```ts
interface CodeModeExecutor {
  readonly id: string
  readonly callStyle?: 'await' | 'direct'
  execute(request: CodeModeRequest, bridge: CodeModeBridge): Promise<CodeModeRunResult>
  close?(): Promise<void>
}
```

QuickJS applies `normalizeCode(source, mode)` automatically. Other JavaScript executors can use it to produce a
function body for their guest. Install bridge functions and prelude helpers in guest global scope first.

An executor must:

- **Fail closed.** If the sandbox is unavailable, return an error such as `EXECUTOR_UNAVAILABLE`. Never fall back to evaluating on the host.
- **Isolate.** The guest's only way out is `bridge.call` / `bridge.load`.
- **Enforce `request.limits`** and stop the guest when `request.signal` aborts.
- **Return errors as `{ code, message }`,** never stack traces.

If an executor throws instead of returning, the tool reports `EXECUTOR_FAILED` and hides the message from the model.

## Publish one MCP code tool (experimental)

Mount the catalog returned by `experimentalMcpCodeTools` on a Web MCP server. Connect upstream MCP clients before
publishing. The host owns their lifecycle and the executor.

```ts
import { experimentalMcpCodeTools } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'
import { createMcpServer } from '@alvin0/ai-agent-sdk-mcp-server'

const executor = createQuickJsCodeExecutor()
const tools = experimentalMcpCodeTools({
  executor, tools: [listOwners], toolSources: [githubMcp],
  allow: ['list_owners', { source: githubMcp.id }], maxCalls: 10,
})
const server = createMcpServer({ id: 'analytics', tools })
```

MCP clients list one tool named `code` (override with `name`). Its description and input schema carry the granted
TypeScript declarations. The full description fits within 16 KiB and lists omitted tools when space permits.
Send `{ code: 'return await tools.list_owners({})' }`.
The response contains `{ result }`. Errors use MCP's `isError` and `structuredContent.error`.

Each HTTP request takes one snapshot of the configured sources for registration and execution.
Each execution owns its call cap and retained result handles. Set `limits` to bound the executor. Supply host policy through `interceptors` and
optional `checkpoint`. Approval requests are denied by default. A host can supply an `approvals` broker for its
own approval channel. The MCP client cannot approve a child call through this tool.
