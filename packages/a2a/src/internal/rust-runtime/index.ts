export interface A2AStream {
  event(bytes: number): number
  observe(kind: number, status: number, hasText: boolean): void
  result(taskId: number): number
  free?(): void
}

interface A2ARustRuntime {
  readonly A2AStream: new (maxEvents: number, maxBytes: number) => A2AStream
}

type Backend = 'native' | 'wasm'
let runtime: { backend: Backend; binding: A2ARustRuntime; canFinalizeWasm: boolean } | undefined

export function getA2ARustRuntime(): A2ARustRuntime | undefined {
  if (runtime?.backend === 'wasm'
    && (!runtime.canFinalizeWasm || typeof FinalizationRegistry !== 'function')) return undefined
  return runtime?.binding
}

export function rustRuntimeBackend(): Backend | undefined {
  return getA2ARustRuntime() === undefined ? undefined : runtime?.backend
}

export function installRustRuntime(
  backend: Backend, binding: unknown, canFinalizeWasm = typeof FinalizationRegistry === 'function',
): boolean {
  if (runtime?.backend === 'native') return true
  if (!hasA2AStream(binding)) return false
  runtime = { backend, binding, canFinalizeWasm }
  return true
}

function hasA2AStream(binding: unknown): binding is A2ARustRuntime {
  if (typeof binding !== 'object' || binding === null || !('A2AStream' in binding)) return false
  const constructor = binding.A2AStream
  if (typeof constructor !== 'function') return false
  const prototype: unknown = constructor.prototype
  if (typeof prototype !== 'object' || prototype === null) return false
  const { event, observe, result } = prototype as Partial<A2AStream>
  return typeof event === 'function' && typeof observe === 'function' && typeof result === 'function'
}
