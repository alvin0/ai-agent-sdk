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
import { createCodeModeTool } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'

const runCode = createCodeModeTool({ executor: createQuickJsCodeExecutor() })

const agent = runtime.agent({ id: 'analyst', model, instructions, tools: [runCode, listRows, listOwners] })
const session = agent.createSession({
  // The host decides which tools code may call. The model cannot widen this.
  experimentalPrograms: [{ tool: 'run_code', allow: ['list_rows', 'list_owners'], maxCalls: 50, exposure: 'code-only' }],
})
```

Use `await tools.list_rows(args)` or bracket notation for names such as `tools['search-issue']`. Each model round receives TypeScript declarations for the effective grant. `renderCodeModeTypes(catalog, { maxBytes })` defaults to 24 KiB. Pass `types: false` to the tool to disable the declarations.

For code-mode agents, use the code-only grant shown above. Omit `exposure` or set it to `'both'` to also expose direct model calls.

Without a grant in `experimentalPrograms`, the tool refuses to run (`PROGRAM_NOT_GRANTED`).

Enable code mode per agent, only for work that pages, filters, joins or aggregates many tool results. On small tasks it costs more tokens than calling tools directly.

## What the host still owns

Every tool call made from code goes through the same admission, policy, approval, checkpoint, interceptor and post-policy stages as a call the model makes directly. Child calls:

- spend the turn's `maxToolCalls` budget;
- never enter the model-visible history;
- carry `parentCallId` (the outer code call) on the context that interceptors receive.

To block mutating tools inside code, deny them in an interceptor `before` hook when `parentCallId` is set.

## Limits

| Limit | Default | Meaning |
|---|---|---|
| `wallMs` | 60 000 | Wall-clock time for one run, including child tool calls |
| `cpuMs` | 5 000 | Guest CPU time; waiting for the host does not count |
| `memoryBytes` | 16 MiB | Guest heap (not a total process limit) |
| `maxSourceBytes` | 32 KiB | Largest accepted source |
| `maxResultBytes` | 16 KiB | Largest JSON result returned to the model |

Every limit must be a positive safe integer. Invalid values throw when the tool is created.

## Writing an executor

```ts
interface CodeModeExecutor {
  readonly id: string
  execute(request: CodeModeRequest, bridge: CodeModeBridge): Promise<CodeModeRunResult>
  close?(): Promise<void>
}
```

An executor must:

- **Fail closed.** If the sandbox is unavailable, return an error such as `EXECUTOR_UNAVAILABLE`. Never fall back to evaluating on the host.
- **Isolate.** The guest's only way out is `bridge.call` / `bridge.load`.
- **Enforce `request.limits`** and stop the guest when `request.signal` aborts.
- **Return errors as `{ code, message }`,** never stack traces.

If an executor throws instead of returning, the tool reports `EXECUTOR_FAILED` and hides the message from the model.
