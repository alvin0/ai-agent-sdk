import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import {
  encodeNativeContextUtf16, getPersistentRustRuntime, getRustRuntime, installRustRuntime, requireRustRuntime,
  rustRuntimeBackend,
} from '../../../../packages/core/src/internal/rust-runtime/index.ts'

async function loadBinding() {
  if (process.env.SDK_TEST_RUST_BACKEND === 'native' && process.env.SDK_TEST_RUST_ADDON) {
    return createRequire(import.meta.url)(process.env.SDK_TEST_RUST_ADDON)
  }
  const stage = resolve(process.env.CARGO_TARGET_DIR ?? 'target', 'sdk-wasm')
  const binding = await import(pathToFileURL(resolve(stage, 'sdk.js')))
  binding.initSync({ module: readFileSync(resolve(stage, 'sdk_bg.wasm')) })
  return binding
}

const binding = await loadBinding()
const replaced = { ...binding }
const steps = []
let missingRuntime
try { requireRustRuntime() } catch (error) { missingRuntime = error.message }
steps.push({ backend: rustRuntimeBackend() ?? null, missingRuntime })
installRustRuntime('wasm', binding, false)
steps.push({ backend: rustRuntimeBackend(), installed: getRustRuntime() === binding, persistent: !!getPersistentRustRuntime() })
installRustRuntime('wasm', replaced, true)
steps.push({ backend: rustRuntimeBackend(), installed: getRustRuntime() === replaced, persistent: !!getPersistentRustRuntime() })
const finalizers = globalThis.FinalizationRegistry
try {
  globalThis.FinalizationRegistry = undefined
  steps.push({ backend: rustRuntimeBackend(), persistent: !!getPersistentRustRuntime() })
} finally {
  globalThis.FinalizationRegistry = finalizers
}
const input = new ArrayBuffer(12)
installRustRuntime('native', binding, false, value => value === input ? 'same original buffer' : undefined)
steps.push({ backend: rustRuntimeBackend(), installed: getRustRuntime() === binding,
  persistent: !!getPersistentRustRuntime(), encoded: encodeNativeContextUtf16(input) })
installRustRuntime('wasm', replaced)
steps.push({ backend: rustRuntimeBackend(), installed: getRustRuntime() === binding,
  persistent: !!getPersistentRustRuntime(), encoded: encodeNativeContextUtf16(input) })
console.log(JSON.stringify(steps, null, 2))
