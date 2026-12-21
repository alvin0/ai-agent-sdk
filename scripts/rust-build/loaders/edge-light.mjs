import * as binding from './sdk.js'
import { installRustRuntime } from '../dist/internal/rust-runtime/index.js'

try {
  binding.initSync({ module: binding.precompiledWasmModule })
  installRustRuntime('wasm', binding, binding.wasmFinalizersAvailable)
} catch (cause) {
  throw new Error('Failed to initialize Rust WASM for __SDK_PACKAGE__ on edge-light', { cause })
}
