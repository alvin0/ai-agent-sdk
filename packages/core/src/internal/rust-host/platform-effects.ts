import { UnsupportedRuntimeError } from '../../platform/unsupported-error.ts'
import { requireRustRuntime } from '../rust-runtime/index.ts'

/** Sample the host once, preserving the receiver and translating a failed clock. */
export function readClock(): number {
  try {
    const value = globalThis.performance.now()
    if (Number.isFinite(value) && value >= 0) return value
  } catch { /* unavailable host clock */ }
  throw new UnsupportedRuntimeError('performance.now')
}

/** Capture the receiver once per identifier, including retries after an all-zero draw.
 * Every draw gets a new buffer, unless the caller supplies one for all of them. */
export function entropySource(kept?: Uint8Array<ArrayBuffer>): (bytes?: number) => string {
  try {
    const receiver = globalThis.crypto
    const fill = receiver.getRandomValues
    return bytes => {
      if (bytes !== undefined) {
        try {
          const data = kept ?? new Uint8Array(bytes)
          Reflect.apply(fill, receiver, [data])
          return String.fromCharCode(...data)
        } catch { /* unavailable host entropy */ }
      }
      throw new UnsupportedRuntimeError('crypto.getRandomValues')
    }
  } catch {
    throw new UnsupportedRuntimeError('crypto.getRandomValues')
  }
}

/** An empty receipt requests another draw. Rust bounds retries and lays out IDs. */
export function randomDraw(bytes: number, layout: 'hex' | 'uuid' | 'raw' | 'model' | 'turn' | 'member',
  kept?: Uint8Array<ArrayBuffer>): string {
  const runtime = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & {
    randomDraw(draw: string, layout: string, attempt: number): string | null | undefined
  }
  try {
    const draw = entropySource(kept)
    for (let attempt = 1; ; attempt++) {
      const result = runtime.randomDraw(draw(bytes), layout, attempt)
      if (result == null) break
      if (result !== '') return result
    }
  } catch { /* unavailable host entropy */ }
  throw new UnsupportedRuntimeError('crypto.getRandomValues')
}

/** Supply raw entropy alongside a pending Rust admission. */
export const entropyRow = (bytes: 8 | 16): string => randomDraw(bytes, 'raw')
