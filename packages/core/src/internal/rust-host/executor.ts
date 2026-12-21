import { getRustRuntime, type RustTask } from '../rust-runtime/index.ts'
import { RedirectError, type RustHost } from './host.ts'
import type { RunRustTaskOptions } from './executor-types.ts'

export type { RunRustTaskOptions, RustErrorCallback } from './executor-types.ts'

export function deferred<T>() {
  let resolve!: (value: T) => void
  let reject!: (error: unknown) => void
  const promise = new Promise<T>((done, fail) => {
    resolve = done
    reject = fail
  })
  return { promise, resolve, reject }
}

export function runRustTask(task: RustTask, host: RustHost, options: RunRustTaskOptions = {}): Promise<unknown> {
  const runtime = getRustRuntime()
  if (typeof runtime?.runJsRustTask !== 'function') {
    throw new Error('@alvin0/ai-agent-sdk-core requires the Rust runtime with JavaScript task execution')
  }
  const args: [RustTask, object, object, (error: unknown) => boolean] = [task, host, options, RedirectError.is]
  if (typeof task.runOwned === 'function') return task.runOwned(args)
  return runtime.runJsRustTask(args)
}
