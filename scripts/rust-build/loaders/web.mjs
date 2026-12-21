import * as binding from './sdk.js'
import { decodeWasmBytes } from './wasm-bytes.js'
import { installRustRuntime, rustRuntimeBackend } from '../dist/internal/rust-runtime/index.js'

async function initialize() {
  if (rustRuntimeBackend() !== undefined || typeof WebAssembly === 'undefined') return
  const bytes = decodeWasmBytes()
  if (bytes === undefined) return
  try {
    await binding.default({ module_or_path: bytes })
  } catch (error) {
    // A browser CSP or a host without the required Wasm capabilities may refuse compilation.
    if (error instanceof WebAssembly.CompileError) return
    throw error
  }
  installRustRuntime('wasm', binding, binding.wasmFinalizersAvailable)
  return binding
}

export const installedWasm = await initialize()
