import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'

const evaluation = process.execArgv.at(process.execArgv.indexOf('-e') + 1)
// Isolated snippets that deep-import Core bypass the conditional entry loader.
if (process.execArgv.includes('-e') && evaluation?.includes('./packages/core/dist/')
    && !evaluation.includes("import '@alvin0/ai-agent-sdk-core'")) {
  const backend = process.env.SDK_TEST_RUST_BACKEND
  const { installRustRuntime } = await import('../../packages/core/dist/internal/rust-runtime/index.js')
  if (backend === 'native') {
    const load = createRequire(import.meta.url)
    installRustRuntime(backend, load(process.env.SDK_TEST_RUST_ADDON))
  } else if (backend === 'wasm') {
    const { wasmStage } = await import('./common.mts')
    const binding = await import(pathToFileURL(resolve(wasmStage, 'sdk.js')).href)
    binding.initSync({ module: readFileSync(resolve(wasmStage, 'sdk_bg.wasm')) })
    installRustRuntime(backend, binding)
  }
}
