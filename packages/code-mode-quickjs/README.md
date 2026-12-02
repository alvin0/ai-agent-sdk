# @alvin0/ai-agent-sdk-code-mode-quickjs

**Experimental.** Names and behaviour may change in any release.

A [code mode](../code-mode/README.md) executor that runs model-written JavaScript in a QuickJS/WASM guest inside a Node worker thread.

Runtime: **Node 22.18+**.

```bash
pnpm add @alvin0/ai-agent-sdk-core @alvin0/ai-agent-sdk-code-mode @alvin0/ai-agent-sdk-code-mode-quickjs
```

```ts
import { createCodeModeTool } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'

const runCode = createCodeModeTool({ executor: createQuickJsCodeExecutor() })
```

## Modes

- **`async` (default):** the code is the body of an async function. `await callTool(name, args)` and `Promise.all` work. Child calls still run one at a time.
- **`sync`:** the code is the body of a synchronous function. `callTool` returns the value directly, and code that uses `async`/`await` is refused (`PROGRAM_ASYNC_UNSUPPORTED`).

## What the guest sees

| Name | What it does |
|---|---|
| `tools.name(args)`, `tools['a-b']` | Calls a granted tool. Await in async mode and use the value directly in sync mode. |
| `callTool(name, args)` | Returns the tool's value, or throws |
| `callToolResult(name, args, { retain: true })` | Also returns `schema` (`validated` or `unchecked`) and a `handle` |
| `loadResult(handle)` | Reads a retained value back in a later run of the same turn |
| `TOOLS` | The granted tools, with their parameters and output contract |

The code must end with `return <json>`.

## Options

| Option | Default | Meaning |
|---|---|---|
| `mode` | `'async'` | See above |
| `quickjsEntry` | the bundled `quickjs-emscripten` | Path or `file:` URL of another QuickJS ESM entry |
| `workerHeapMb` | 64 | V8 old-generation cap for the worker thread |
| `maxReplyBytes` | 256 KiB | Largest tool result passed into the guest |
| `observer` | — | `workerStarted` / `workerExited` diagnostics; a throwing observer is ignored |

CPU, wall-clock, heap, source and result limits come from the code mode tool's `limits`.

## Isolation

- **The guest:** no filesystem, network, environment or module access. Its only way out is the bridge to the scheduler.
  - A QuickJS interrupt enforces guest CPU time.
  - A timer enforces wall-clock time.
  - The QuickJS heap is capped.
- **The worker around the guest:** ordinary host code, spawned with an empty `env` and a capped V8 heap. It is not a security boundary by itself. For untrusted workloads with sensitive data, run the host in a container or VM.
- **Missing QuickJS:** if the QuickJS entry is missing, every run fails closed with `EXECUTOR_UNAVAILABLE`.
