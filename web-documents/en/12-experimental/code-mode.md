# Code Mode

**Experimental.** Code mode is new in **0.1.19**, off by default, and its names
and behaviour may change in any release.

In code mode the model writes one short JavaScript program instead of making one
tool call per model round. The program calls the tools you grant as
`tools.name(args)`, filters, joins or counts their results, and returns only the
answer. Only the program's result enters the model's context.

Code mode builds on [program tools](/en/12-experimental/programmatic-tools): the
code tool is a program, and every call it makes goes through the scheduler like
a direct call.

## When to enable it

Enable code mode per agent, and only for work that pages, filters, joins or
aggregates many tool results. On small tasks it costs more tokens than calling
tools directly.

The figures below come from one live model configuration (`gpt-6-luna`, medium
effort) measured against pre-registered gates. Token figures are uncached input
plus output per correct task.

| Workload | Result compared with code mode off | Recommendation |
| --- | --- | --- |
| Filter, join, paginate, multi-source (S1) | Correct 74% → 100%; tokens −79% (`code-only`), −77% (`both`); p95 latency −39% | Enable with `code-only` |
| Single lookups (S2) | Same correctness; tokens +18% (`code-only`), +52% (`both`) | Leave off |
| 48 MCP tools behind one grant (S3-MCP) | Same correctness; uncached tokens +86%, tokens including cached input −44%; against `both`, −24% (the gate required −30%) | Enable only when prompt caching is unavailable or the catalog is large |
| Mixed small tasks, held-out (S3, 26 families) | Same correctness (0 pp, CI −3.9 to +4.6 pp); tokens +28%; p50 latency +345 ms | Enable per agent, not globally |
| Write safety (S4) | 0 unauthorized effects in 18 attempts | Keep a policy that blocks writes from code |
| Sequential lookups (S5) | p50 latency +20% | Children still run one at a time |

The S3-MCP row needs care. Hiding a large catalog behind one code tool means the
model no longer receives every tool schema each round. That saving shows up when
cached input is billed like other input. When your provider caches the prompt,
the uncached cost rose instead.

Limits of this evidence: one model configuration, a development cohort the
authors had seen, no conversion to currency, and prompt caching that depends on
the provider. Measure your own workload before you enable code mode widely.
The reports, written in Vietnamese, are
[development](https://github.com/alvin0/ai-agent-sdk/blob/main/docs/evaluations/code-mode-development-2026-12-03/report.md)
and
[held-out](https://github.com/alvin0/ai-agent-sdk/blob/main/docs/evaluations/code-mode-held-out-2026-12-03/report.md).

## Install

```bash
pnpm add @alvin0/ai-agent-sdk-core @alvin0/ai-agent-sdk-code-mode @alvin0/ai-agent-sdk-code-mode-quickjs
```

| Package | Runtime | Contents |
| --- | --- | --- |
| `@alvin0/ai-agent-sdk-code-mode` | Universal | `codeMode`, `createCodeModeTool`, the `CodeModeExecutor` contract, `renderCodeModeTypes`, `experimentalMcpCodeTools`. It never evaluates code. |
| `@alvin0/ai-agent-sdk-code-mode-quickjs` | Node 22.18+ | `createQuickJsCodeExecutor`, which runs code in a QuickJS/WASM guest inside a Node worker thread |

## Configure it per agent

Give the runtime one shared executor, opt each agent in, and narrow the grant per
session:

```ts
import { createAgentRuntime } from '@alvin0/ai-agent-sdk-core'
import { codeMode } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'

const runtime = await createAgentRuntime({
  providers,
  experimentalCodeMode: codeMode({ executor: createQuickJsCodeExecutor() }),
})

const agent = runtime.agent({
  id: 'analyst', model, instructions,
  tools: [listRows, listOwners],
  experimentalCodeMode: { allow: ['list_rows', 'list_owners'], maxCalls: 50 },
})

const session = agent.createSession({
  experimentalCodeMode: { allow: ['list_rows'], maxCalls: 10 },
})
```

The runtime option only supplies the executor. No agent uses code mode until it
sets `experimentalCodeMode` to `true` or to an object.

| Level | Option | What it accepts |
| --- | --- | --- |
| Runtime | `experimentalCodeMode: codeMode({ executor, limits?, prelude?, types? })` | The shared executor and default limits |
| Agent | `experimentalCodeMode: true \| { allow?, maxCalls?, exposure?, limits?, toolName?, provider? }` | Opt-in. `provider` overrides the runtime executor for this agent. `toolName` defaults to `run_code`. |
| Session | `experimentalCodeMode: false \| { allow?, maxCalls?, exposure?, limits? }` | Narrows the agent's grant, or `false` to turn code mode off |

A session can only narrow. Each of the following throws `TypeError` when the
session is created:

- naming a tool or source the agent did not grant;
- a `maxCalls` above the agent's (the default cap is 1,000);
- a limit above the agent's, or an unknown limit key;
- `exposure: 'both'` when the agent uses `code-only`;
- enabling code mode for an agent that did not opt in.

If an agent opts in and neither the runtime nor the agent supplies an executor,
`runtime.agent()` throws a `TypeError` with code `CODE_MODE_EXECUTOR_MISSING`.
An existing tool with the code tool's name (`run_code` or your `toolName`) also
throws `TypeError`.

`experimentalCodeMode: false` on a resumed session restores the normal tool list
and retracts the code declarations sent earlier.

## Grants

`allow` lists what the program may call. Mix literal tool names and tool source
selectors:

```ts
const ops = runtime.agent({
  id: 'ops', model, instructions,
  toolSources: [github],
  experimentalCodeMode: { allow: ['list_owners', { source: github.id }], exposure: 'code-only' },
})
```

- **Default grant.** Without `allow`, the grant covers the agent's and the
  session's own tools and their tool sources. Skill tools and team tools stay
  with the model.
- **Selectors.** `{ source: id }` grants every tool that source currently
  publishes. Each program run takes a snapshot of the names, so tools a source
  adds later are picked up by the next run.
- **Size.** Each `allow` you write accepts up to 64 entries. A program refuses to
  start with `PROGRAM_GRANT_TOO_LARGE` when more than 256 existing tools resolve.
  Names that do not exist take no slot.
- **Reserved names.** `submit_result` and `request_user_input` are SDK control
  tools. Naming `submit_result` in `allow` throws `TypeError`; the model always
  submits a result directly. A grant may include `request_user_input` explicitly.
- **Native tools** (provider-hosted) stay with the model. Naming a configured
  native tool in `allow` throws `TypeError`.
- **Team roles.** A restricted managed-team role uses code mode only when its
  `tools` list names the code tool.

### Exposure

| `exposure` | Granted tools in the model's tool list | Use it when |
| --- | --- | --- |
| `code-only` (default for `experimentalCodeMode`) | Hidden; reachable only through the program | Most code-mode workloads. It used fewer tokens than `both` in every suite that measured both. |
| `both` | Still listed; the model may call them directly or from code | You want a tool callable from code while keeping direct calls, for example a write that your interceptor blocks inside code |

Narrowing a session grant does not reveal tools: every tool the agent marked
`code-only` stays hidden from direct calls, including tools selected by source.
A forced `toolChoice` that names a hidden tool throws `TypeError` before the
model request.

## What the model sees

The model sees one tool, `run_code` by default, that takes `{ code }`. Its
description tells the model to sample an unknown output shape first, filter and
count inside the program, and return only the final answer.

Each model round also carries TypeScript declarations for the effective grant,
recomputed every round so they follow changes in tool sources:

```ts
declare const tools: {
  /** List rows for a table. */
  list_rows(input: { table: string; cursor?: string }): Promise<{ rows: Array<unknown>; next?: string }>;
  /** Find the owner of a row. */
  list_owners(input: { ids: Array<string> }): Promise<unknown>; /* output shape unknown: inspect a sample first */
};
```

- **Output types** come from a tool's `experimentalOutputSchema`. Without one the
  return type is `unknown` and the declaration asks the model to inspect a
  sample.
- **Call syntax follows the executor.** The default async executor declares
  `Promise<T>` and the model writes `await tools.list_rows(args)`. A synchronous
  executor (`mode: 'sync'`) declares `T` and the model writes
  `tools.list_rows(args)`. Names that are not identifiers use brackets:
  `tools['search-issue'](args)`.
- **Size.** Declarations are capped at 24 KiB. Tools that do not fit are named in
  an `Omitted` comment; the program can still read their schemas from `TOOLS`.
  Pass `types: false` to `codeMode()` or `createCodeModeTool()` to send no
  declarations.

Inside the QuickJS guest the program can also use:

| Name | What it does |
| --- | --- |
| `tools.name(args)` | Calls a granted tool and returns its value, or throws |
| `callTool(name, args)` | The same, for a name held in a variable |
| `callToolResult(name, args, { retain: true })` | Also returns `schema` (`validated` or `unchecked`) and a `handle` |
| `loadResult(handle)` | Reads a retained value back in a later run in the same turn |
| `TOOLS` | The granted tools with their parameters and output contract |
| `console.log`, `info`, `warn`, `error` | Captured into `logs` |

The program may be a function body that ends with `return`, a fenced JavaScript
block, a standalone `async () => { ... }` arrow, or a final expression. Children
run one at a time, even under `Promise.all`.

## Limits

| Limit | Default | Meaning |
| --- | --- | --- |
| `wallMs` | 60,000 | Wall-clock time for one run, including child execution and excluding approval and user-input waits. At most 2,147,483,647 ms |
| `cpuMs` | 5,000 | Guest CPU time. Time spent waiting for the host does not count. At most 2,147,483,647 ms |
| `memoryBytes` | 16 MiB | Guest heap; not a limit on the whole process |
| `maxSourceBytes` | 32 KiB | Largest accepted program source |
| `maxLogBytes` | 16 KiB | Total console output kept; an empty entry costs one byte |
| `maxResultBytes` | 16 KiB | Largest JSON result returned to the model |

Set limits on `codeMode({ limits })`, on the agent, or narrower on the session.
Omitted limits take the defaults. Every limit must be a positive safe integer;
an invalid value throws when the tool is created. `wallMs` and `cpuMs` above
2,147,483,647 ms are rejected because they would overflow a timer.

The QuickJS executor adds its own options:

| Option | Default | Meaning |
| --- | --- | --- |
| `mode` | `'async'` | `'sync'` makes calls return values directly; top-level `await` is then refused with `PROGRAM_ASYNC_UNSUPPORTED` |
| `quickjsEntry` | bundled `quickjs-emscripten` | Path or `file:` URL of another QuickJS ESM entry |
| `workerHeapMb` | 64 | V8 old-generation cap for the worker thread |
| `maxReplyBytes` | 256 KiB | Largest tool result passed into the guest |
| `observer` | none | `workerStarted` and `workerExited` diagnostics |

### Waiting for a person does not count

When a child call waits for an approval or for an answer to
`request_user_input`, the wall clock pauses. The wait is excluded from the turn,
executor and program deadlines. For a custom tool that waits for a person
(`awaitsPerson: true`), only its `execute` body is excluded. Cancellation stays active during the wait. The
code tool's own tool deadline (`timeoutMs` or the runtime's
`maxToolDurationMs`) still applies to the rest of the run and reports
`TOOL_TIMEOUT`.

## Child calls keep host policy

Every call made from code goes through the same admission, policy, approval,
checkpoint, interceptor and post-policy stages as a direct call. Child calls:

- spend the turn's `maxToolCalls` budget, and `maxCalls` caps them per run;
- never enter the model-visible history;
- carry `parentCallId`, the outer code call, on the context interceptors and
  checkpoints receive.

To block a mutating tool inside code, deny it in an interceptor when
`parentCallId` is set:

```ts
const session = agent.createSession({
  interceptors: [{
    name: 'no-writes-from-code',
    async before(call, next) {
      if (call.toolName === 'write_file' && call.parentCallId) {
        return { kind: 'deny', reason: 'Direct writes only' }
      }
      return next()
    },
  }],
})
```

With `code-only`, a tool denied inside code is unreachable altogether. Prefer
leaving mutating tools out of `allow`. To grant one in code while keeping direct
calls, use `exposure: 'both'`.

When a granted child concludes the turn, the program can still finish
processing its result. The outer program result is recorded in history and the
turn ends before another model request.

## Results, logs and usage

A successful run returns:

```json
{
  "result": { "overdue": 3 },
  "toolsUsed": [{ "name": "list_rows", "calls": 4, "failed": 0 }],
  "logs": ["page 1: 50 rows"]
}
```

- `toolsUsed` counts calls and failures for up to 126 distinct granted names.
  Further granted names are counted in a row with `bucket: "other-granted"`;
  calls to tools outside the grant go to `bucket: "not-granted"`.
- `logs` is present when the program logged something. When logs overflow
  `maxLogBytes`, `logsDropped` reports the dropped entries and UTF-8 bytes. Logs
  emitted before an error are kept; output stops once result encoding begins.
- The rendered response goes through the usual tool output budget and the
  `read_tool_output` spill store.

A failed program is a failed tool call with an error `code`. Its message is
followed by one JSON line with `toolsUsed` and any `logs`, so the model can
correct the program:

```text
code:    PROGRAM_FAILED
message: <error message>
         {"toolsUsed":[{"name":"list_rows","calls":1,"failed":0}],"logs":["ok"]}
```

### Error codes

| Code | Meaning |
| --- | --- |
| `CODE_MODE_EXECUTOR_MISSING` | Thrown by `runtime.agent()`: the agent opted in and no executor was configured |
| `EXECUTOR_UNAVAILABLE` | The QuickJS entry is missing. Nothing was evaluated |
| `EXECUTOR_FAILED` | The executor threw or its worker failed. A thrown message is hidden from the model |
| `EXECUTOR_EXITED` | The worker exited during the run |
| `INVALID_EXECUTOR_CONFIG` | A direct executor call received invalid limits |
| `PROGRAM_NOT_GRANTED` | The code tool ran without a program grant |
| `PROGRAM_GRANT_TOO_LARGE` | More than 256 existing tools resolved |
| `PROGRAM_DEADLINE` | The run exceeded `wallMs` |
| `PROGRAM_FAILED` | The program threw, including when it exceeded `cpuMs` or did not catch a failed child call |
| `PROGRAM_NO_RESULT` | The program returned nothing |
| `PROGRAM_RESULT_TOO_LARGE`, `PROGRAM_PROJECTION_TOO_LARGE` | The result exceeded `maxResultBytes` |
| `NON_JSON_VALUE` | The result is not lossless JSON |
| `PROGRAM_PENDING` | The program awaited a promise nothing will settle |
| `PROGRAM_ASYNC_UNSUPPORTED`, `PROGRAM_MODULES_UNSUPPORTED` | Top-level `await` in sync mode, or `import`/`require` |
| `PRELUDE_FAILED` | The host `prelude` failed |
| `TOOL_ABORTED` | The turn was cancelled |
| `TOOL_TIMEOUT` | The code tool's own tool deadline expired |

Inside the program a failed child call throws an error whose message starts with
its code, for example `PROGRAM_TOOL_NOT_ALLOWED` (not granted),
`PROGRAM_CALL_CAP` (over `maxCalls`), `PROGRAM_REPLY_TOO_LARGE` (over
`maxReplyBytes`), `PROGRAM_INVALID_ARGUMENTS`, or a tool error such as
`TOOL_DENIED`. The program can catch it; otherwise the run fails with
`PROGRAM_FAILED`.

## Failure modes

- **Missing executor fails closed.** An agent that opts in without an executor
  fails at `runtime.agent()`. A missing QuickJS entry fails each run with
  `EXECUTOR_UNAVAILABLE`. An executor never falls back to evaluating code on the
  host.
- **Grants are fixed per run.** The program sees the tools resolved when it
  started. After a tool source disconnects, later programs no longer see its
  tools, and calls to them fail with `PROGRAM_TOOL_NOT_ALLOWED`.
- **Programs cannot call programs.** A grant naming another program tool,
  including itself, throws when the session is created.
- **Retained handles end with the turn.** `callToolResult(..., { retain: true })`
  may report `retainRefused` instead of a handle when the store refuses the value.

## Lower-level seam

To register the code tool yourself, create it with `createCodeModeTool` and grant
it through `experimentalPrograms`. This seam defaults to `exposure: 'both'`:

```ts
import { createCodeModeTool } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'

const runCode = createCodeModeTool({
  executor: createQuickJsCodeExecutor(),
  limits: { wallMs: 20_000 },
})
const agent = runtime.agent({ id: 'analyst', model, instructions, tools: [runCode, listRows, listOwners] })
const session = agent.createSession({
  experimentalPrograms: [{ tool: 'run_code', allow: ['list_rows', 'list_owners'], maxCalls: 20, exposure: 'code-only' }],
})
```

Use either this seam or `experimentalCodeMode` for one code tool, not both: a
session grant that names the agent's configured code tool throws `TypeError`.

To run code somewhere other than QuickJS, implement `CodeModeExecutor`
(`id`, optional `callStyle`, `execute(request, bridge)`, optional `close()`).
An executor must fail closed with an error such as `EXECUTOR_UNAVAILABLE`, give
the guest no way out except `bridge.call` and `bridge.load`, enforce
`request.limits`, stop when `request.signal` aborts, and return errors as
`{ code, message }` without stack traces. `normalizeCode(source, mode)` turns
fenced code, arrows and final expressions into a function body for a JavaScript
guest.

## Publish one MCP `code` tool

`experimentalMcpCodeTools` returns a catalog with a single tool, `code` by
default, for `createMcpServer`. MCP clients call your local tools and connected
upstream MCP tools through it:

```ts
import { experimentalMcpCodeTools } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'
import { createMcpServer } from '@alvin0/ai-agent-sdk-mcp-server'

const tools = experimentalMcpCodeTools({
  executor: createQuickJsCodeExecutor(),
  tools: [listOwners],
  toolSources: [github],
  allow: ['list_owners', { source: github.id }],
  maxCalls: 10,
})
const server = createMcpServer({ id: 'analytics', tools })
```

- Connect upstream MCP clients before publishing. The host owns their lifecycle
  and the executor.
- The tool's description and input schema carry the granted TypeScript
  declarations. The whole description fits in 16 KiB and names omitted tools
  when there is room. A custom `description` over 16 KiB throws `TypeError`.
- A client sends `{ "code": "return await tools.list_owners({})" }` and receives
  `{ result }`. Logs and usage are not returned. Errors use MCP `isError` with
  `structuredContent.error`; internal exceptions are redacted.
- Each HTTP request takes one snapshot of the configured sources, used for both
  listing and execution, and owns its own call cap and retained results.
- Set `limits` to bound the executor. Supply host policy through `interceptors`
  and an optional `checkpoint`. Approval requests are denied unless you pass an
  `approvals` broker for your own approval channel; the MCP client cannot approve
  a child call.

Serve it like any other MCP server; see [MCP Server](/en/07-mcp/mcp-server).

## Security notes

- **Only granted tools are reachable.** The model cannot widen a grant, and a
  session can only narrow the agent's. Calls outside the grant fail with
  `PROGRAM_TOOL_NOT_ALLOWED`.
- **The guest is isolated.** QuickJS runs as WASM with no filesystem, network,
  environment or module access. Its only way out is the bridge to the scheduler.
  A QuickJS interrupt enforces guest CPU time and the guest heap is capped.
- **The worker is not a boundary by itself.** Each run gets a new Node worker
  thread, started with an empty `env` and a capped V8 heap, and terminated when
  the run ends. It is ordinary host code. For untrusted workloads with sensitive
  data, run the host in a container or VM.
- **A `prelude` has no extra authority.** Host helper code runs in the guest
  before the program and reaches tools only through the same bridge.

## Read next

- [Program tools](/en/12-experimental/programmatic-tools) — grants and the nested tool port
- [Permissions](/en/03-tools/permissions) — interceptors and approvals
- [MCP Server](/en/07-mcp/mcp-server) — hosting the `code` tool
- [Experimental](/en/12-experimental/) — other provisional areas
