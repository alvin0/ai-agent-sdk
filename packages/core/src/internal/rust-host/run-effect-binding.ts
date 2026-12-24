import { requireRustRuntime } from "../rust-runtime/index.ts"

export function effectReceipt<T>(...args: unknown[]): T {
  return requireRustRuntime().coreJsGlue("runEffects", args) as T
}

type Carrier = (run: object, ...args: unknown[]) => unknown

/** All runs share the carriers. This gives one run its own copy of each method. */
export function methodBinder(short: Record<string, Carrier>, long: Record<string, Carrier>) {
  const [pairs, wide] = [Object.entries(short), Object.entries(long)]
  return (run: Record<string, unknown>) => {
    for (const [name, call] of pairs) run[name] = (a: unknown, b: unknown) => call(run, a, b)
    for (const [name, call] of wide) {
      run[name] = (a: unknown, b: unknown, c: unknown, d: unknown) => call(run, a, b, c, d)
    }
  }
}
