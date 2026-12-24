import { getRustRuntime } from '../rust-runtime/index.ts'
import { runRustTask } from './executor.ts'
import { createRustHost, type RustCallback } from './host.ts'
import { policyInput, runRustPolicy, type PolicyFault } from './policy.ts'

export function requireCompositionRuntime() {
  const runtime = getRustRuntime()
  if (!runtime?.compositionPolicy || !runtime.compositionTask || !runtime.CompositionQueue
    || !runtime.CompositionAttempt) {
    throw new Error('The @alvin0/ai-agent-sdk-core package requires the Rust runtime for composition')
  }
  return runtime
}

export function bindCompositionMethods(
  target: object, dispatch: (state: object, method: string, ...args: unknown[]) => unknown,
  state: object, names: readonly string[], enumerable: boolean,
): void {
  for (const name of names) {
    Object.defineProperty(target, name, {
      value: dispatch.bind(undefined, state, name), configurable: true, writable: true, enumerable,
    })
  }
}

export function compositionPolicy<T>(
  operation: string, input: unknown, effect?: (kind: string, payload: unknown) => unknown,
  rehydrate?: (fault: PolicyFault) => unknown,
): T {
  return runRustPolicy(requireCompositionRuntime().compositionPolicy, operation, input, effect, rehydrate)
}

export function compositionTask<T>(operation: string, input: unknown, name: string, invoke: RustCallback): Promise<T> {
  const task = requireCompositionRuntime().compositionTask(operation, policyInput(input))
  return runRustTask(task, createRustHost({ callbacks: new Map([[name, invoke]]) })) as Promise<T>
}

/** Tag values outside the JSON scalar domain without reading host objects. */
export function scalar(value: unknown): unknown {
  if (value == null || typeof value === 'string' || typeof value === 'boolean') return value
  if (typeof value === 'number' && Number.isFinite(value)) return value
  return typeof value === 'number' || typeof value === 'bigint' ? { type: typeof value, value: String(value) }
    : { type: typeof value }
}

export function compositionSteps<T>(operation: string, effects: Readonly<Record<string, (input: never) => unknown>>,
  facts: unknown = null): Promise<T> {
  return compositionTask(operation, facts, 'composition', payload => {
    const [kind, input] = payload as [string, never]
    const callback = Object.hasOwn(effects, kind) ? effects[kind] : undefined
    return Reflect.apply(callback!, effects, [input])
  })
}
