# Upgrading to the Rust core

> Draft. The version with the Rust core is not released yet. The comparison with 0.1.19 that this guide relies on is in [upgrade-check-0.1.19.md](perf/upgrade-check-0.1.19.md).

The SDK takes its decisions in Rust now. Node.js loads a native add-on, browsers and edge runtimes load WebAssembly. The TypeScript API stays the same: code that compiles against 0.1.19 compiles without a change, and all entry points and package names are the same.

Most applications only install the new version. Read on if one of these points concerns you:

- You deploy to an edge platform, to a browser with a strict Content Security Policy, or to React Native.
- You deploy only the files that a tool has traced, for example with Next.js.
- You build your server into one file.
- You have a limit for the size of `node_modules`, an image or a function.

## Install

Update all packages of the SDK together, and name the core in the same command. A new core works with companion packages of 0.1.19, but a new companion needs the new core, and pnpm can keep an old core when you update a single provider:

```sh
pnpm add @alvin0/ai-agent-sdk-core@<version> @alvin0/ai-agent-sdk-provider-openai@<version>
```

The core has one optional dependency per platform, and npm installs the one that fits:

| System | Package `@alvin0/ai-agent-sdk-core-native-…` |
|---|---|
| macOS | `darwin-arm64`, `darwin-x64` |
| Linux with glibc | `linux-arm64-gnu`, `linux-x64-gnu` |
| Linux with musl, for example Alpine | `linux-arm64-musl`, `linux-x64-musl` |
| Windows | `win32-arm64-msvc`, `win32-x64-msvc` |

There is no install script and no compiler is needed.

**Without the add-on the SDK uses WebAssembly.** The results are the same, a run needs more CPU time. This happens by itself in these cases:

- on another platform, or when optional dependencies were not installed (`--omit=optional`, or a lock file made on another system)
- with `node --no-addons`
- in worker threads
- on Node.js without Node-API 10, which means before 22.14
- on Deno

## Check your host

| Host | What to do |
|---|---|
| Node.js, Bun, Deno | nothing |
| Jest, Vitest | nothing |
| Next.js, Node and Edge routes | works without a setting. To use the native add-on with Turbopack or with `output: 'standalone'`, see below |
| Cloudflare Workers | the module has about 30 MB without compression, the limit is 64 MB. Use a compatibility date of 2025-05-05 or later, or the flag `enable_weak_ref` |
| Vercel Edge and other platforms with a limit of 1 to 4 MB | **does not fit.** Use the Node.js runtime of the platform, or stay on 0.1.19 |
| Browsers with a Content Security Policy | allow `'wasm-unsafe-eval'` in `script-src` |
| Engines without WebAssembly, for example Hermes in React Native | **not supported.** Stay on 0.1.19, or run the agent on a server |
| One file built with esbuild | works as ESM and CommonJS. For the browser use `format: 'esm'`, because `format: 'iife'` does not allow the top-level `await` of the module. The file has about 13 MB and uses WebAssembly unless the add-on is installed next to it |

### The native add-on in Next.js

With the default configuration, a webpack build loads the add-on and a Turbopack build uses WebAssembly. Both load the add-on when the core stays outside the bundle:

```js
// next.config.mjs
export default {
  serverExternalPackages: ['@alvin0/ai-agent-sdk-core'],
}
```

With `output: 'standalone'` the add-on also has to be copied into the deployment, because Next.js does not find it by itself. Without the second setting the server runs on WebAssembly:

```js
export default {
  output: 'standalone',
  serverExternalPackages: ['@alvin0/ai-agent-sdk-core'],
  outputFileTracingIncludes: {
    '/**': ['./node_modules/@alvin0/ai-agent-sdk-core-native-*/**'],
  },
}
```

The add-on makes the deployment about 53 MB larger. Edge routes always use WebAssembly.

## Size

| | 0.1.19 | Rust core |
|---|---:|---:|
| Core, download | 1.4 MB | 37.6 MB |
| Native add-on of the platform, download | – | 21.7 MB |
| Core and add-on, installed | 4.9 MB | 139 MB |
| WebAssembly module for an edge bundle, compressed | – | 9.0 MB |
| First import, native / WebAssembly | 170 ms | 92 ms / 169 ms |
| First run, native / WebAssembly | 35 ms | 22 ms / 77 ms |
| Memory after the first run, native / WebAssembly | 71 MiB | 92 MiB / 108 MiB |

Measured on 2027-01-02 on Linux x64 with Node.js 24.13, medians of five starts.

## What can behave differently

The comparison with 0.1.19 covers runs, tools, hooks, approvals, teams, memory, compaction, providers, MCP, A2A, the sandbox and stored data. Session snapshots, memory stores, journals and auth files of 0.1.19 are read as before.

These are the differences that a usual application can meet:

- **Limits and aborts of parallel tools.** A call that ended in time keeps its result when a slower sibling runs into `maxToolDurationMs`. 0.1.19 could report it as `TOOL_TIMEOUT`.
- **A full history in the middle of a step.** The whole step is refused. 0.1.19 stored the part that fitted.
- **Values that JSON cannot hold**, in `meta` or in the result of an interceptor: the event shows the JSON form, as the model reads it. 0.1.19 showed the value itself.
- **When `step-end` arrives.** It comes before the `beforeStep` callback of the next step, before the `PreCompact` hook and before the `Notification` hook of the step limit. In 0.1.19 it could come behind them. The order among the events is the same.
- **Broken connections.** A reply whose last event has arrived counts as complete, also when the connection breaks right behind it. 0.1.19 ended with `TRANSPORT`.
- **Malformed provider events.** An event whose required field has a wrong type ends the stream with `MALFORMED_RESPONSE`. 0.1.19 ignored some of them and reported others as `TRANSPORT`.
- **Options are read once** when a function is called. Getters and proxies on an options object are not read again. A callback that you replace during a run still works at once.
- **Wrong types are refused earlier.** A `toolChoice`, `interceptors` or `mode` of a wrong type fails at the start, not at the first use.
- **Error texts** of malformed values name the field. Error classes and codes are the same.

If your tests compare exact span orders, count reads of a getter or spy on methods of SDK classes, also read [what is still different](perf/upgrade-check-0.1.19.md#what-is-still-different) and [callback-parity.md](perf/callback-parity.md).

## Memory

A long process needs about 1.3 to 1.5 times the memory of 0.1.19, and the level stays the same over time. Closed sessions are released when the event loop turns. A test or a benchmark with a fake model that answers at once, without any I/O, should give the event loop a turn between sessions, otherwise memory grows.

## New: message board and team memory

Managed teams have two new options, `messageBoard` and `memory`. Both are off until you set them. See [the message board](multi-agent.md#a-message-board-for-managed-teams) and [shared memory](multi-agent.md#shared-memory-for-a-managed-team).

## Going back

Install 0.1.19 again for all packages. Session snapshots, memory stores, journals and auth files that the new version wrote are read by 0.1.19 with the same result.
