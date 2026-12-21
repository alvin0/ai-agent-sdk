import { requireRustRuntime } from "../rust-runtime/index.ts"

type Entry = (runtime: object, method: string, ...args: unknown[]) => unknown
var entries: WeakMap<() => object, Entry> | undefined

export function sessionFlow<T>(host: () => object, method: string, ...args: unknown[]): T {
  const runtime = requireRustRuntime()
  entries ??= new WeakMap()
  let entry = entries.get(host)
  if (!entry) {
    entry = runtime.coreJsGlue("sessionFlow", [host()]) as Entry
    entries.set(host, entry)
  }
  return entry(runtime, method, ...args) as T
}
