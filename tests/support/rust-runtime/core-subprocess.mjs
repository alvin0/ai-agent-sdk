import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { installRustRuntime } from '../../../packages/core/src/internal/rust-runtime/index.ts'
import { installRustRuntime as installA2ARustRuntime } from '../../../packages/a2a/src/internal/rust-runtime/index.ts'

async function loadWasm(directory) {
  const stage = resolve(process.env.CARGO_TARGET_DIR ?? fileURLToPath(new URL('../../../target', import.meta.url)),
    directory)
  const binding = await import(pathToFileURL(resolve(stage, 'sdk.js')).href)
  binding.initSync({ module: readFileSync(resolve(stage, 'sdk_bg.wasm')) })
  return binding
}

const forced = process.env.SDK_TEST_RUST_BACKEND
// Source imports bypass the package loaders that install these bindings.
if (forced === 'wasm') {
  installRustRuntime('wasm', await loadWasm('sdk-wasm'))
  installA2ARustRuntime('wasm', await loadWasm('sdk-wasm-a2a'))
} else if (forced === 'native') {
  const require = createRequire(import.meta.url)
  const binding = require(process.env.SDK_TEST_RUST_ADDON)
  installRustRuntime('native', binding)
  installA2ARustRuntime('native', binding)
} else {
  await import('../../../packages/core/dist-node/index.js')
  const built = await import('../../../packages/core/dist/internal/rust-runtime/index.js')
  const backend = built.rustRuntimeBackend()
  const binding = built.getRustRuntime()
  if (backend === undefined || binding === undefined) throw new Error('The probe requires built Core Rust artifacts.')
  installRustRuntime(backend, binding)
  await import('./a2a.ts')
}
