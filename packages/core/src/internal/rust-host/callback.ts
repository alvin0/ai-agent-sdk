import { requireRustRuntime } from '../rust-runtime/index.ts'
import { runRustTask } from './executor.ts'
import { createRustHost } from './host.ts'

/** Run an opaque host callback while retaining its result or thrown value. */
export async function callRustHost<T>(name: string, invoke: () => T | Promise<T>, signal?: AbortSignal): Promise<T> {
  let result: T
  const host = createRustHost({ callbacks: new Map([[name, async () => {
    result = await invoke()
    return null
  }]]) })
  await runRustTask(requireRustRuntime().callHost(name, 'null'), host, {
    opaqueErrors: true, ...(signal === undefined ? {} : { signal }),
  })
  return result!
}
