import { ModelAdapter } from '@alvin0/ai-agent-sdk-core'

// BEGIN @generated public types

export type Callback = (payload: unknown, signal: AbortSignal) => unknown

export interface JournalState {
  policy<T>(operation: string, input: unknown): T;
  task(operation: string, input: unknown, signal?: AbortSignal, scopedCallbacks?: ReadonlyMap<string,
    Callback>): Promise<unknown>;
}

interface Runtime {
  glue(method: string, args: unknown[], hooks: object): unknown;
  callHost(name: string, payload: string): unknown;
  journal(options: unknown, callbacks: ReadonlyMap<string, Callback>, rehydrateError: (error: unknown,
    resolveHandle: (value: unknown) => unknown) => unknown): JournalState;
  task(operation: string, input: unknown, callbacks: ReadonlyMap<string, Callback>, signal?: AbortSignal,
    rehydrateError?: (error: unknown, resolveHandle: (value: unknown) => unknown) => unknown): Promise<unknown>;
  borrow<T>(name: string, callback: () => T): T;
  policy<T>(operation: string, input: unknown, dispatch?: (kind: string, payload: unknown) => unknown,
    rehydrate?: (type: string, message: string) => Error | undefined): T;
  effect(operation: string, callback: Callback, signal?: AbortSignal): Promise<unknown>;
}
// END @generated public types

export function requireRuntime(): Runtime {
  const key = Symbol.for('@alvin0/ai-agent-sdk/observation-companions')
  const runtime = (ModelAdapter as unknown as Record<symbol, Runtime | undefined>)[key]
  if (!runtime) throw new Error('The observability-node package requires the core Rust runtime')
  return runtime
}
