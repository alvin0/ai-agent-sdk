import { createRustHost, runRustTask, type RustCallback } from '../../internal/rust-host/index.ts'
import type { RunRustTaskOptions } from '../../internal/rust-host/executor.ts'
import { requireTeamRuntime } from './team-runtime.ts'

export function managedTask<T>(operation: string, callbacks: Record<string, RustCallback>,
  options?: RunRustTaskOptions): Promise<T> {
  return runRustTask(requireTeamRuntime().teamWorkerTask(operation),
    createRustHost({ callbacks: new Map(Object.entries(callbacks)) }), {
      opaqueErrors: true, decodeResult: value => value ?? undefined, ...options,
    }) as Promise<T>
}