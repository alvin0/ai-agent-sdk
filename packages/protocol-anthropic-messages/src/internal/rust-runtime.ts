interface AnthropicStream {
  opened(slot: number, nativeKey?: number): void
  nativeOwner(key: number): number
  nextNative(start: number): number
  close(slot: number, isAnswer: boolean): boolean
  canRecoverJson(endTurn: boolean): boolean
  finish(stop: number): number
  free?(): void
}

interface AnthropicRequest {
  accept(role: number): boolean
  cacheGroup(): number
  free?(): void
}

export interface WireRuntime {
  readonly AnthropicStream: new (jsonOutput: boolean) => AnthropicStream
  readonly AnthropicRequest: new () => AnthropicRequest
  anthropicThinkingBudget(requested: number, maxTokens: number): number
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
