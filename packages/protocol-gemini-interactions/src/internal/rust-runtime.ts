interface GeminiStream {
  nextIndex(): number
  observeToolCall(): void
  finish(status: string): number
  getNumber(key: number): number
  getOther(handle: number): number
  openNumber(key: number, index: number): void
  openOther(handle: number, index: number): void
  closeNumber(key: number): void
  closeOther(handle: number): void
  free?(): void
}

export interface WireRuntime {
  readonly GeminiStream: new () => GeminiStream
  geminiStepKind(type: string): number
  geminiDeltaAction(kind: number, type: string): number
  geminiRequestPlan(kinds: Uint8Array): Uint8Array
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
