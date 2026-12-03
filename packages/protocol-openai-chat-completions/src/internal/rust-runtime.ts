interface ChatStreamPolicy {
  followChoice(index: number): boolean
  nextBlock(): number
  finish(reason: string): void
  readonly finishKind: number
  free?(): void
}

export interface WireRuntime {
  readonly ChatStreamPolicy: new () => ChatStreamPolicy
  chatMessagePlan(kinds: Uint8Array, assistant: boolean): Uint8Array
  chatToolOrder(indexes: Float64Array): Uint32Array
  chatThinkPlan(source: Uint16Array, state: number, flush: boolean): Uint32Array
  chatThinkPlanText?(source: string, state: number, flush: boolean): Uint32Array
}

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
