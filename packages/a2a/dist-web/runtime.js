import * as binding from './sdk.js'
import wasmBytes from './wasm-bytes.js'
import { installRustRuntime, rustRuntimeBackend } from '../dist/internal/rust-runtime/index.mjs'

function initialize() {
  if (rustRuntimeBackend() !== undefined || typeof WebAssembly === 'undefined') return
  if (typeof Uint8Array.fromBase64 !== 'function' && typeof atob !== 'function') return
  const bytes = typeof Uint8Array.fromBase64 === 'function'
    ? Uint8Array.fromBase64(wasmBytes)
    : Uint8Array.from(atob(wasmBytes), value => value.charCodeAt(0))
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
}

initialize()
