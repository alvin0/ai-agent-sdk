import type { ResponsesWireRuntime } from './response-wire-contract.ts'

export type WireRuntime = ResponsesWireRuntime

type RustBackend = 'native' | 'wasm'
let current: {
  readonly backend: RustBackend
  readonly binding: WireRuntime
  readonly canFinalizeWasm: boolean
} | undefined

export function getWireRuntime(): WireRuntime | undefined {
  return current?.binding
}

export function getPersistentWireRuntime(): WireRuntime | undefined {
  if (current?.backend === 'wasm'
    && (!current.canFinalizeWasm || typeof FinalizationRegistry !== 'function')) return undefined
  return current?.binding
}

export function rustRuntimeBackend(): RustBackend | undefined {
  return current?.backend
}

export function installRustRuntime(
  backend: RustBackend, binding: WireRuntime, canFinalizeWasm = typeof FinalizationRegistry === 'function',
): void {
  if (current?.backend === 'native') return
  current = { backend, binding, canFinalizeWasm }
}
