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

/** Capture the receiver once per identifier, including retries after an all-zero draw. */
export function entropySource(): (bytes?: number) => string {
  try {
    const receiver = globalThis.crypto
    const fill = receiver.getRandomValues
    return bytes => {
      if (bytes !== undefined) {
        try {
          const data = new Uint8Array(bytes)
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

/** An empty receipt requests another draw. Rust bounds retries and formats IDs. */
export function randomIdentifier(bytes: 8 | 16, uuid: boolean): string {
  return sample(bytes, uuid, false)
}

/** Supply raw entropy alongside a pending Rust admission. Empty draws need
 * a synchronous retry decision before the next clock or sequence read. */
export function entropyRow(bytes: 8 | 16): string {
  return sample(bytes, false, true)
}

function sample(bytes: 8 | 16, uuid: boolean, raw: boolean): string {
  const runtime = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & {
    randomDraw(draw: string, uuid: boolean, attempt: number): string | null | undefined
  }
  try {
    const draw = entropySource()
    for (let attempt = 1; ; attempt++) {
      const row = draw(bytes)
      if (raw && row !== '\0'.repeat(bytes)) return row
      const result = runtime.randomDraw(row, uuid, attempt)
      if (result == null) break
      if (result !== '') return result
    }
  } catch { /* unavailable host entropy */ }
  throw new UnsupportedRuntimeError('crypto.getRandomValues')
}
