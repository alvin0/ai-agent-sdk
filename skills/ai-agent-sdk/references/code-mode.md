# Code mode (experimental)

New in 0.1.19, off by default, names may change. The model writes one short
JavaScript program that calls granted tools as `tools.name(args)`; only the
program's result enters context. Built on program grants — read
[tools.md](tools.md) (experimental programs) first.

```bash
pnpm add @alvin0/ai-agent-sdk-core @alvin0/ai-agent-sdk-code-mode @alvin0/ai-agent-sdk-code-mode-quickjs
```

| Package | Runtime | Exports |
| --- | --- | --- |
| `@alvin0/ai-agent-sdk-code-mode` | Universal | `codeMode`, `createCodeModeTool`, `CodeModeExecutor` (+ `Request`/`Bridge`/`RunResult`/`Limits`/`Error` types), `DEFAULT_CODE_MODE_LIMITS`, `DEFAULT_CODE_MODE_TOOL_NAME` (`run_code`), `resolveCodeModeLimits`, `renderCodeModeTypes`, `normalizeCode`, `experimentalMcpCodeTools` |
| `@alvin0/ai-agent-sdk-code-mode-quickjs` | Node 22.18+ | `createQuickJsCodeExecutor({ mode?, quickjsEntry?, workerHeapMb?, maxReplyBytes?, observer? })` |

Core types (root): `ExperimentalCodeModeProvider`, `ExperimentalCodeModeConfig`,
`ExperimentalCodeModeScope`.

## When to enable

Per agent, only for paging/filtering/joining/aggregating many tool results.
Evidence (one model config, `gpt-6-luna` medium; uncached input + output per
correct task):

| Workload | vs off | Use |
| --- | --- | --- |
| Filter/join/paginate/multi-source | correct 74%→100%, tokens −79% (`code-only`) / −77% (`both`) | `code-only` |
| Single lookups | tokens +18% / +52% | off |
| 48 MCP tools, one grant | uncached +86%, incl. cache −44% | only without prompt caching or with a large catalog |
| Mixed small tasks (held-out) | same correctness, tokens +28%, p50 +345 ms | per agent, never global |

Reports: `docs/evaluations/code-mode-development-2026-12-03/report.md`,
`docs/evaluations/code-mode-held-out-2026-12-03/report.md`.

## Three-tier configuration

```ts
import { createAgentRuntime } from '@alvin0/ai-agent-sdk-core'
import { codeMode } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'

const runtime = await createAgentRuntime({
  providers,
  experimentalCodeMode: codeMode({ executor: createQuickJsCodeExecutor() }), // shared executor; enables nothing
})
const agent = runtime.agent({
  id: 'analyst', model, instructions, tools: [listRows, listOwners], toolSources: [github],
  experimentalCodeMode: { allow: ['list_rows', { source: github.id }], maxCalls: 50 }, // or `true`
})
const session = agent.createSession({ experimentalCodeMode: { allow: ['list_rows'], maxCalls: 10 } })
```

| Tier | Shape |
| --- | --- |
| Runtime | `codeMode({ executor, limits?, prelude?, types?: false })` |
| Agent | `true \| { allow?, maxCalls?, exposure?, limits?, toolName?, provider? }` |
| Session | `false \| { allow?, maxCalls?, exposure?, limits? }` — narrow only |

- Agent opts in without any provider → `runtime.agent()` throws `TypeError`, `code: 'CODE_MODE_EXECUTOR_MISSING'`.
- Session widening (unknown tool/source, higher `maxCalls` or limit, unknown limit key, `both` over agent `code-only`) → `TypeError` at `createSession`.
- Session config on an agent without code mode → `TypeError`. Session `false` (also on resume) restores normal tools and retracts declarations.
- Existing tool named `run_code`/`toolName` → `TypeError`. Session `experimentalPrograms` naming the configured code tool → `TypeError`.
- `maxCalls` default 1,000 (also the maximum). Children also spend the turn's `maxToolCalls`.

## Grants

- Default `allow`: agent + session tools and their tool sources. Skill, team and native tools stay with the model.
- `{ source: id }` selects every tool a source publishes; names snapshot per program run.
- User-written `allow` ≤ 64 entries; > 256 existing resolved tools → `PROGRAM_GRANT_TOO_LARGE`. Missing names take no slot.
- `submit_result` in `allow` → `TypeError`. `request_user_input` may be granted explicitly. Configured native tool in `allow` → `TypeError`.
- `exposure`: `code-only` (default for `experimentalCodeMode`) hides granted tools from direct calls; `both` keeps them listed. Session narrowing never un-hides agent `code-only` tools (selectors included). Forced `toolChoice` naming a hidden tool → `TypeError`.
- Restricted managed-team roles get code mode only if role `tools` names the code tool.

## What the model sees

One tool (`run_code`) taking `{ code }`, plus per-round TypeScript declarations
(context section, recomputed each round, ≤ 24 KiB, overflow listed in an
`Omitted` comment):

```ts
declare const tools: {
  /** List rows for a table. */
  list_rows(input: { table: string; cursor?: string }): Promise<unknown>; /* output shape unknown: inspect a sample first */
};
```

Output types come from `experimentalOutputSchema`. Async executor (`callStyle: 'await'`,
default) → `await tools.x(args)`, `Promise<T>`; `mode: 'sync'` (`callStyle: 'direct'`) →
`tools.x(args)`, `T`. Non-identifier names: `tools['a-b'](args)`.

Guest globals: `tools`, `callTool(name, args)`, `callToolResult(name, args, { retain: true })`
→ `{ value, schema, handle?, retainRefused? }`, `loadResult(handle)` (same turn),
`TOOLS`, `console.{log,info,warn,error}`. Accepts function body with `return`,
fenced JS, standalone `async () => {}` arrow, or final expression. Children run
one at a time, even under `Promise.all`.

## Limits (`CodeModeLimits`)

| Key | Default | Note |
| --- | --- | --- |
| `wallMs` | 60 000 | Excludes approval/user-input waits; ≤ 2 147 483 647 |
| `cpuMs` | 5 000 | Guest CPU only; ≤ 2 147 483 647 |
| `memoryBytes` | 16 MiB | Guest heap |
| `maxSourceBytes` | 32 KiB | |
| `maxLogBytes` | 16 KiB | Empty entry costs 1 byte |
| `maxResultBytes` | 16 KiB | JSON result |

Positive safe integers only; invalid → `RangeError` from `resolveCodeModeLimits`
at tool creation (`TypeError` from agent/session config). QuickJS
extras: `workerHeapMb` 64, `maxReplyBytes` 256 KiB (larger child result →
`PROGRAM_REPLY_TOO_LARGE` in guest).

Waits for approval, `request_user_input`, or the `execute` body of an
`awaitsPerson: true` tool pause turn, executor and program deadlines;
cancellation stays live. The code tool's own `timeoutMs`/`maxToolDurationMs`
still yields `TOOL_TIMEOUT`.

## Policy

Child calls pass admission, policy, approval, checkpoint, interceptors and
post-policy; never enter model history; carry `parentCallId`. Block writes from
code:

```ts
agent.createSession({ interceptors: [{ name: 'no-writes-from-code', async before(call, next) {
  if (call.toolName === 'write_file' && call.parentCallId) return { kind: 'deny', reason: 'Direct writes only' }
  return next()
} }] })
```

Under `code-only` a denied tool is unreachable; prefer omitting mutating tools
from `allow`, or use `exposure: 'both'`. A child that concludes the turn lets the
program finish; the outer result is recorded and the turn ends.

## Results and errors

Success: `{ result, toolsUsed, logs?, logsDropped? }`. `toolsUsed` rows
`{ name, calls, failed }` for up to 126 granted names, then
`{ bucket: 'other-granted' | 'not-granted', calls, failed }`. Output passes the
normal tool output budget and `read_tool_output` spill.

Failure: failed tool call with `code`; message + `\n` + JSON `{ toolsUsed, logs?, logsDropped? }`.

| Code | Cause |
| --- | --- |
| `EXECUTOR_UNAVAILABLE` | QuickJS entry missing; nothing evaluated |
| `EXECUTOR_FAILED` / `EXECUTOR_EXITED` | Executor threw (message hidden) / worker error or exit |
| `INVALID_EXECUTOR_CONFIG` | Direct executor call with bad limits |
| `PROGRAM_NOT_GRANTED` | Code tool without a grant |
| `PROGRAM_GRANT_TOO_LARGE` | > 256 tools resolved |
| `PROGRAM_DEADLINE` | `wallMs` exceeded |
| `PROGRAM_FAILED` | Uncaught throw, `cpuMs` interrupt, uncaught child failure |
| `PROGRAM_NO_RESULT` / `NON_JSON_VALUE` | No return / not lossless JSON |
| `PROGRAM_RESULT_TOO_LARGE` / `PROGRAM_PROJECTION_TOO_LARGE` | Over `maxResultBytes` |
| `PROGRAM_PENDING` | Awaiting a promise nothing settles |
| `PROGRAM_ASYNC_UNSUPPORTED` / `PROGRAM_MODULES_UNSUPPORTED` | Top-level `await` in sync mode / `import`, `require` |
| `PRELUDE_FAILED` | Host prelude failed |
| `TOOL_ABORTED` / `TOOL_TIMEOUT` | Cancelled / outer tool deadline |

Child failures throw inside the guest as `CODE: message` (`PROGRAM_TOOL_NOT_ALLOWED`,
`PROGRAM_CALL_CAP`, `PROGRAM_REPLY_TOO_LARGE`, `PROGRAM_INVALID_ARGUMENTS`,
`TOOL_DENIED`, ...); catchable.

## Low-level seam

```ts
const runCode = createCodeModeTool({ executor: createQuickJsCodeExecutor(), limits: { wallMs: 20_000 } })
const agent = runtime.agent({ id: 'a', model, instructions, tools: [runCode, listRows] })
agent.createSession({ experimentalPrograms: [{ tool: 'run_code', allow: ['list_rows'], maxCalls: 20, exposure: 'code-only' }] })
```

Defaults to `exposure: 'both'`. Options: `executor`, `name?`, `description?`,
`types?: false`, `limits?`, `prelude?`.

Custom executor: `{ id, callStyle?: 'await' | 'direct', execute(request, bridge), close?() }`.
Must fail closed (never evaluate on host), expose only `bridge.call`/`bridge.load`,
enforce `request.limits`, stop on `request.signal`, return `{ code, message }`
without stacks. `normalizeCode(source, mode)` produces a guest function body.

## MCP `code` tool

```ts
import { experimentalMcpCodeTools } from '@alvin0/ai-agent-sdk-code-mode'
import { createMcpServer } from '@alvin0/ai-agent-sdk-mcp-server'

const tools = experimentalMcpCodeTools({
  executor: createQuickJsCodeExecutor(), tools: [listOwners], toolSources: [github],
  allow: ['list_owners', { source: github.id }], maxCalls: 10,
  // optional: name ('code'), description (≤ 16 KiB), limits, prelude, interceptors, checkpoint, approvals, logger
})
const server = createMcpServer({ id: 'analytics', tools })
```

Clients list one tool; description + input schema carry declarations (≤ 16 KiB).
Response `{ result }` only (no logs/usage); errors via `isError` +
`structuredContent.error`, internal exceptions redacted. One source snapshot per
HTTP request. Approvals denied by default; pass an `approvals` broker for a host
channel. Connect upstream MCP clients before publishing; host owns their
lifecycle and the executor.

## Security

QuickJS/WASM guest: no fs, network, env or modules; CPU interrupt; heap cap. One
new Node worker per run, empty `env`, capped V8 heap, terminated after — not a
security boundary alone; use a container/VM for untrusted workloads with
sensitive data. Only granted tools are reachable; the model cannot widen grants.
