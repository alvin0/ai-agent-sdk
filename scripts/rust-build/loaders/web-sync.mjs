import * as binding from './sdk.js'
import { decodeWasmBytes } from './wasm-bytes.js'
import { installRustRuntime, rustRuntimeBackend } from '../dist/internal/rust-runtime/index.js'

function initialize() {
  if (rustRuntimeBackend() !== undefined || typeof WebAssembly === 'undefined') return
  const bytes = decodeWasmBytes()
  if (bytes === undefined) return
  let module
  try {
    module = new WebAssembly.Module(bytes)
  } catch (error) {
    // A browser CSP or a host without the required Wasm capabilities may refuse compilation.
    if (error instanceof WebAssembly.CompileError) return
    throw error
  }
  binding.initSync({ module })
  installRustRuntime('wasm', binding, binding.wasmFinalizersAvailable)
  return binding
}

export const installedWasm = initialize()
