import { appendFileSync, readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { resolve } from 'node:path'
import { afterAll, expect, vi } from 'vitest'
import * as a2aDist from '../../packages/a2a/dist/internal/rust-runtime/index.mjs'
import * as a2aSrc from '../../packages/a2a/src/internal/rust-runtime/index.ts'
import * as mcpDist from '../../packages/mcp/dist/internal/rust-runtime/index.js'
import * as mcpSrc from '../../packages/mcp/src/internal/rust-runtime/index.ts'
import * as sandboxDist from '../../packages/sandbox/dist/internal/rust-runtime/index.js'
import * as sandboxSrc from '../../packages/sandbox/src/internal/rust-runtime/index.ts'
import * as coreDist from '../../packages/core/dist/internal/rust-runtime/index.js'
import * as coreSrc from '../../packages/core/src/internal/rust-runtime/index.ts'
import * as anthropicDist from '../../packages/protocol-anthropic-messages/dist/internal/rust-runtime/index.js'
import * as anthropicSrc from '../../packages/protocol-anthropic-messages/src/internal/rust-runtime.ts'
import * as geminiDist from '../../packages/protocol-gemini-interactions/dist/internal/rust-runtime/index.js'
import * as geminiSrc from '../../packages/protocol-gemini-interactions/src/internal/rust-runtime.ts'
import * as chatDist from '../../packages/protocol-openai-chat-completions/dist/internal/rust-runtime/index.js'
import * as chatSrc from '../../packages/protocol-openai-chat-completions/src/internal/rust-runtime.ts'
import * as responsesDist from '../../packages/protocol-responses/dist/internal/rust-runtime/index.js'
import * as responsesSrc from '../../packages/protocol-responses/src/internal/rust-runtime.ts'
import { runtimePackages } from './common.mts'

// The binding counter must not introduce live calls during primordial probes.
const applyBinding = Reflect.apply

type Backend = 'native' | 'wasm'

interface Loader {
  installRustRuntime(backend: Backend, binding: never): void
  rustRuntimeBackend(): Backend | undefined
}

const loaders: Record<string, readonly Loader[]> = {
  a2a: [a2aSrc, a2aDist],
  mcp: [mcpSrc, mcpDist],
  sandbox: [sandboxSrc, sandboxDist],
  core: [coreSrc, coreDist],
  'protocol-anthropic-messages': [anthropicSrc, anthropicDist],
  'protocol-gemini-interactions': [geminiSrc, geminiDist],
  'protocol-openai-chat-completions': [chatSrc, chatDist],
  'protocol-responses': [responsesSrc, responsesDist],
}

const backend = process.env.SDK_TEST_RUST_BACKEND
const observations = process.env.SDK_TEST_RUST_DISPATCH
const engineMode = process.env.SDK_TEST_RUN_ENGINE
const experimentalRunEngine = engineMode === "1" || engineMode === "coverage" || engineMode === "only"

function fields(value: unknown, excluded: readonly string[] = []): string {
  return typeof value === "object" && value !== null
    ? Object.keys(value).filter(key => !excluded.includes(key)).sort().join(",") || "empty"
    : "empty"
}

function sessionCapabilities(args: unknown): string {
  if (!Array.isArray(args)) return "unknown"
  const host = args[0] as { definition?: {
    mode?: string; compaction?: unknown; maxTurns?: unknown; maxToolCalls?: unknown;
    outputFormat?: { type?: string }; nativeTools?: readonly unknown[]; skills?: readonly unknown[];
    contextSections?: readonly unknown[]; toolChoice?: unknown; experimentalCodeMode?: unknown;
  }; options?: unknown } | undefined
  const invocation: unknown = args[2]
  const definition = host?.definition
  if (!definition) return "unknown"
  const capabilities = [
    definition.mode ?? "unknown",
    definition.compaction === false ? "compaction=off" : "compaction=on",
    definition.maxTurns === "auto" ? "turns=auto" : "turns=bounded",
    definition.maxToolCalls === "auto" ? "tools=auto" : "tools=bounded",
    "output=" + (definition.outputFormat?.type ?? "default"),
    ...(definition.nativeTools?.length ? ["native-tools"] : []),
    ...(definition.skills?.length ? ["skills"] : []),
    ...(definition.contextSections?.length ? ["context-sections"] : []),
    ...(definition.toolChoice ? ["tool-choice"] : []),
    ...(definition.experimentalCodeMode ? ["code-mode"] : []),
  ]
  return capabilities.join("/") +
    "/options=" + fields(host?.options, ["registry", "conversationId"]) +
    "/invocation=" + fields(invocation, ["signal"])
}
if ((backend !== 'native' && backend !== 'wasm') || !observations) {
  throw new Error('Start the suite through scripts/test-rust-runtime.mts.')
}

const load = createRequire(import.meta.url)
const addon = backend === 'native' ? load(process.env.SDK_TEST_RUST_ADDON!) as Record<string, unknown> : undefined
const dispatch: Record<string, number> = {}
const directPrototypes = new WeakSet<object>()

function listen(binding: Record<string, unknown>, slug: string): Record<string, unknown> {
  const record = (key = slug): void => { dispatch[key] = (dispatch[key] ?? 0) + 1 }
  if (experimentalRunEngine && slug === "core" && typeof binding.AgentSessionEngine === "function") {
    const prototype = binding.AgentSessionEngine.prototype as object
    const descriptor = Object.getOwnPropertyDescriptor(prototype, "startTurn")
    if (typeof descriptor?.value === "function" && !directPrototypes.has(prototype)) {
      const start: (...args: unknown[]) => unknown = descriptor.value
      Object.defineProperty(prototype, "startTurn", {
        ...descriptor,
        value(this: unknown, ...args: unknown[]) {
          record("owned-direct-turn")
          return applyBinding(start, this, args)
        },
      })
      directPrototypes.add(prototype)
    }
  }
  const observed = Object.fromEntries(Object.entries(binding).map(([name, value]) => [name, typeof value === 'function'
    ? new Proxy(value, {
      apply(target, receiver: unknown, args: unknown[]) {
        record()
        if (experimentalRunEngine && slug === "core") {
          let legacy: string | undefined
          if (name === "coreJsGlue" && args[0] === "sessionRunHandle") {
            record("legacy-agent-run")
            legacy = "session/" + sessionCapabilities(args[1])
          } else if (name === "agentJsBridge") {
            if (args[0] === "run" || args[0] === "runTurn" || args[0] === "deliverTurn") {
              const [options] = args[1] as readonly unknown[]
              legacy = String(args[0]) + "/" + fields(options, ["registry", "signal", "config", "history"])
            } else if (args[0] === "managedTeam") {
              const [command, , options] = args[1] as readonly unknown[]
              if (command === "init") legacy = "team/" + fields(options, ["registry", "lead"])
            }
          }
          if (legacy !== undefined && (engineMode === "coverage" || engineMode === "only")) {
            record("legacy:" + legacy)
            if (process.env.SDK_TEST_RUN_ENGINE_FILE_COUNTS === "1") {
              const file = expect.getState().testPath
              if (file !== undefined) {
                const area = file.startsWith(process.cwd() + "/") ? file.slice(process.cwd().length + 1) : file
                record("legacy-file:" + area + "\t" + legacy)
              }
            }
            if (engineMode === "only") throw new Error("Legacy run engine invoked for " + legacy)
          }
        }
        return applyBinding(target, receiver, args)
      },
      construct(target, args: unknown[], newTarget) {
        record()
        if (experimentalRunEngine && slug === "core") {
          if (name === "AgentSessionEngine") record("owned-agent-session")
          if (name === "TeamSessionEngine") record("owned-team-session")
        }
        return Reflect.construct(target, args, newTarget)
      },
    }) : value]))
  return observed
}

function loadWasm(wasmStage: string): Record<string, unknown> {
  const binding = load(resolve(wasmStage, 'sdk.js')) as Record<string, unknown>
  if (typeof binding.initSync !== 'function') throw new Error(`Missing WASM initializer in ${wasmStage}.`)
  binding.initSync({ module: readFileSync(resolve(wasmStage, 'sdk_bg.wasm')) })
  return binding
}

for (const { slug, wasmStage } of runtimePackages) {
  const targets = loaders[slug]
  if (!targets) throw new Error(`No unit test loader for ${slug}.`)
  const binding = listen(addon ?? loadWasm(wasmStage), slug)
  for (const target of targets) {
    // Generated binding contracts are checked separately for every runtime package.
    target.installRustRuntime(backend, binding as never)
    if (target.rustRuntimeBackend() !== backend) throw new Error(`Failed to select ${backend} for ${slug}.`)
  }
}

// Some CLI specs reset the module cache to replay a top-level command. Keep
// the forced bindings installed when those specs reload the facades.
vi.doMock('../../packages/core/dist/internal/rust-runtime/index.js', () => coreDist)
vi.doMock('../../packages/protocol-anthropic-messages/dist/internal/rust-runtime/index.js', () => anthropicDist)
vi.doMock('../../packages/protocol-gemini-interactions/dist/internal/rust-runtime/index.js', () => geminiDist)
vi.doMock('../../packages/protocol-openai-chat-completions/dist/internal/rust-runtime/index.js', () => chatDist)
vi.doMock('../../packages/protocol-responses/dist/internal/rust-runtime/index.js', () => responsesDist)
vi.doMock('../../packages/sandbox/dist/internal/rust-runtime/index.js', () => sandboxDist)

afterAll(() => appendFileSync(observations, JSON.stringify(dispatch) + '\n'))
