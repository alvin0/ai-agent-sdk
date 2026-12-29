import { AgentRuntimeConstructionError, checkPreflightAbort, invalidPreflight,
  type ConstructionFailure } from './errors.ts'
import { compositionPolicy, scalar } from '../../internal/rust-host/composition.ts'

export function identityValue(value: unknown) {
  const captured = scalar(value)
  return captured && typeof captured === 'object' ? false : captured ?? null
}

function invalid(signal?: AbortSignal): never {
  checkPreflightAbort(signal)
  throw invalidPreflight()
}

export function identitySweep<T>(operation: string, input: unknown, signal: AbortSignal | undefined,
  read: (kind: string, payload: unknown) => unknown) {
  checkPreflightAbort(signal)
  return compositionPolicy<T>(operation, input, read, fault => {
    checkPreflightAbort(signal)
    return new AgentRuntimeConstructionError(fault as unknown as ConstructionFailure)
  })
}

/** An identity plan owns the original objects up to the first method pass.
 * A partial capture can never run again, a successful capture has stable identity. */
export class MethodCapture<P extends object, T> {
  private readonly sources = new WeakMap<P, readonly object[]>()
  private readonly captured = new WeakMap<P, readonly T[]>()

  remember(plan: P, sources: readonly object[]) {
    this.sources.set(plan, Object.freeze(sources))
    return plan
  }

  methods(plan: P, signal: AbortSignal | undefined, read: (sources: readonly object[]) => T[]) {
    checkPreflightAbort(signal)
    const result = this.captured.get(plan)
    if (result) return result
    const sources = this.sources.get(plan)
    if (!sources) return invalid(signal)
    this.sources.delete(plan)
    try {
      const views = Object.freeze(read(sources))
      this.captured.set(plan, views)
      return views
    } catch { return invalid(signal) }
  }
}
