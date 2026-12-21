import { getRustRuntime } from '../rust-runtime/index.ts'
import type { RustTask } from '../rust-runtime/index.ts'
import { runRustTask, type RunRustTaskOptions } from './executor.ts'
import { createRustHost, type RustCallback } from './host.ts'

export function installCompanionBridge(adapter: object): void {
  Object.defineProperty(adapter, Symbol.for('@alvin0/ai-agent-sdk/companion-bridge'), {
    get() {
      const runtime = getRustRuntime()
      if (typeof runtime?.codeModeCall !== 'function' || typeof runtime.codeModeRun !== 'function') return undefined
      return {
        codeModeCall(operation: string, args: string): string {
          return runtime.codeModeCall(operation, args)
        },
        codeModeRun(input: unknown, handler: RustCallback): Promise<unknown> {
          const task = runtime.codeModeRun(JSON.stringify(input))
          return runRustTask(task, createRustHost({ callbacks: new Map([['executeProgram', handler]]) }))
        },
      }
    },
  })
}

export function installCompanionTaskHost(adapter: object): void {
  Object.defineProperty(adapter, Symbol.for('@alvin0/ai-agent-sdk/companion-task-host'), {
    value(
      task: RustTask, callbacks: ReadonlyMap<string, RustCallback>,
      options: Pick<RunRustTaskOptions, 'signal' | 'settleAfterAbort' | 'rehydrateUnhandledError' | 'errorCallbacks'>,
    ): Promise<unknown> {
      return runRustTask(task, createRustHost({ callbacks }), { ...options, opaqueErrors: true })
    },
  })
}
