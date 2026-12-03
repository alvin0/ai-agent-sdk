import { appendFileSync, readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { resolve } from 'node:path'
import { afterAll } from 'vitest'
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
if ((backend !== 'native' && backend !== 'wasm') || !observations) {
  throw new Error('Start the suite through scripts/test-rust-runtime.mts.')
}

const load = createRequire(import.meta.url)
const addon = backend === 'native' ? load(process.env.SDK_TEST_RUST_ADDON!) as Record<string, unknown> : undefined
const dispatch: Record<string, number> = {}

function listen(binding: Record<string, unknown>, slug: string): Record<string, unknown> {
  const record = (): void => { dispatch[slug] = (dispatch[slug] ?? 0) + 1 }
  return Object.fromEntries(Object.entries(binding).map(([name, value]) => [name, typeof value === 'function'
    ? new Proxy(value, {
      apply(target, receiver: unknown, args: unknown[]) {
        record()
        return Reflect.apply(target, receiver, args)
      },
      construct(target, args: unknown[], newTarget) {
        record()
        return Reflect.construct(target, args, newTarget)
      },
    }) : value]))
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

afterAll(() => appendFileSync(observations, JSON.stringify(dispatch) + '\n'))
