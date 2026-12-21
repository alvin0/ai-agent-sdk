import { createRustHost, runRustTask } from '../../internal/rust-host/index.ts'
import { requireToolRuntime } from './tool-runtime.ts'
export { requireToolRuntime } from './tool-runtime.ts'

// Keep bridge encoding stable if application code replaces JSON.stringify or JSON.parse.
const encode = JSON.stringify
const decode = JSON.parse

export function toolPolicy<T>(operation: string, input: unknown): T {
  return decode(requireToolRuntime().toolPolicy(operation, encode(input))) as T
}

export async function toolCallback<T>(
  name: 'execute' | 'approve' | 'spill', callback: () => T | Promise<T>,
): Promise<T> {
  const runtime = requireToolRuntime()
  let result: { value: T } | undefined
  const host = createRustHost({
    callbacks: new Map([[name, async () => {
      result = { value: await callback() }
      // The executor transports completion and errors. Return values stay in the host.
      return null
    }]]),
  })
  await runRustTask(runtime.toolCallback(name), host, { opaqueErrors: true })
  if (!result) throw runtime.coreJsGlue('missingToolCallback', [])
  return result.value
}
