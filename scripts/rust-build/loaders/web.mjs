import * as binding from './sdk.js'
import { installRustRuntime, rustRuntimeBackend } from '../dist/internal/rust-runtime/index.js'

async function readBytes() {
  if (typeof globalThis.Deno?.readFile === 'function') {
    const base = import.meta.url
    try {
      return await globalThis.Deno.readFile(new URL('../dist-edge/sdk_bg.wasm', base))
    } catch {
      // Deno can deny filesystem access, or the application may be bundled.
    }
  }
  return (await import('./wasm-bytes.js')).inflateWasmBytes()
}

async function initialize() {
  if (rustRuntimeBackend() !== undefined || typeof WebAssembly === 'undefined') return
  const bytes = await readBytes()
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
