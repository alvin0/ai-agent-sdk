import { callSyncEffect } from './policy.ts'
export { callSyncEffect } from './policy.ts'
import { requireRustRuntime } from '../rust-runtime/index.ts'

type LeafBinding = 'leafPolicy' | 'LeafAssembler' | 'LeafObservationQueue'

export function requireLeafBinding<K extends LeafBinding>(name: K) {
  const binding = requireRustRuntime()[name]
  if (typeof binding !== 'function') throw new Error('@alvin0/ai-agent-sdk-core requires the Core leaf Rust bindings')
  return binding
}

export function leafPolicy<T, Payload = unknown>(
  operation: string, input: unknown, dispatch?: (kind: string, input: Payload) => unknown,
): T {
  return callSyncEffect(requireLeafBinding('leafPolicy'), operation, input, dispatch)
}

/** Carry exceptional doubles through JSON without coercing other values. */
export function numberFact(value: unknown): number | string | null {
  if (typeof value !== 'number') return null
  if (Object.is(value, -0)) return '-0'
  return Number.isFinite(value) ? value : String(value)
}
