import { requireRustRuntime } from "../rust-runtime/index.ts"

export function effectReceipt<T>(...args: unknown[]): T {
  return requireRustRuntime().coreJsGlue("runEffects", args) as T
}
