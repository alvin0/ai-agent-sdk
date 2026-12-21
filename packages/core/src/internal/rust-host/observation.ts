import { callSyncEffect } from './leaf.ts'
import { callRustHost } from './callback.ts'
import { createRustHost } from './host.ts'
import { runRustTask } from './executor.ts'
import { getRustRuntime, type RustRuntime } from '../rust-runtime/index.ts'

export function requireObservationRuntime(): RustRuntime {
  const runtime = getRustRuntime()
  if (typeof runtime?.observationPolicy !== 'function') {
    throw new Error('@alvin0/ai-agent-sdk-core requires a Rust runtime for observation')
  }
  return runtime
}

export function observationPolicy<T, Payload = unknown>(
  operation: string,
  input: unknown,
  dispatch?: (kind: string, input: Payload) => unknown,
  rehydrate?: (type: string, message: string) => Error | undefined,
): T {
  return callSyncEffect(requireObservationRuntime().observationPolicy, operation, input, dispatch,
    error => rehydrate?.(error.type!, error.message))
}

/** Borrow host values for a synchronous effect without copying callbacks or their results. */
export function observationEffect<T>(kind: string, callback: () => T): T {
  let result!: T
  observationPolicy(kind, null, () => {
    result = callback()
    return null
  })
  return result
}

export async function observationAsyncEffect<T>(
  kind: string, callback: () => T | Promise<T>,
): Promise<T> {
  requireObservationRuntime()
  return callRustHost(kind, callback)
}

export function observationTask<T>(
  kind: string, input: unknown, signal: AbortSignal, callback?: () => unknown,
): Promise<T> {
  const host = createRustHost(callback === undefined ? {} : { callbacks: new Map([[kind, callback]]) })
  const task = requireObservationRuntime().observationTask(kind, JSON.stringify(input))
  return runRustTask(task, host, { signal }) as Promise<T>
}

export function observationTimestamp(): string {
  return observationEffect('wallTimestamp', () => new Date().toISOString())
}
