import { runRustTask } from './executor.ts'
import { createRustHost, type RustCallback } from './host.ts'
import { numberFact } from './leaf.ts'
import { requireRustRuntime } from '../rust-runtime/index.ts'

export async function runHostEffect<T>(
  operation: string,
  deadline: number,
  capability: string,
  run: () => PromiseLike<T>,
  effects: ReadonlyMap<string, RustCallback>,
): Promise<T> {
  let result!: T
  const callbacks = new Map(effects)
  callbacks.set(capability, async () => {
    result = await run()
    return null
  })
  const task = requireRustRuntime().observationTask(operation, JSON.stringify(numberFact(deadline)))
  await runRustTask(task, createRustHost({ callbacks }), {})
  return result
}
