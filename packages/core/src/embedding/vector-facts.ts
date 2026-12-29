import type { EmbeddingVector } from './result.ts'
import { requireEmbeddingRuntime } from './rust.ts'

export type Values = readonly number[]

/** Iterate instead of using Array.some, which skips missing elements. */
export function scan(values: Values, copy?: number[]): number {
  let index = 0
  for (const value of values) {
    if (!Number.isFinite(value)) return index
    copy?.push(value)
    index++
  }
  return -1
}

function coordinates(entries: EmbeddingVector[], rows: Float64Array, values: Values[]) {
  for (const vector of entries) {
    const offset = values.length * 4
    const data = vector.values
    const array = Array.isArray(data)
    rows[offset + 1] = array ? data.length : -1
    rows[offset + 2] = array ? scan(data) : -1
    values.push(data)
    if (!array || rows[offset + 2]! >= 0) return
  }
  for (let i = 0; i < entries.length; i++) rows[i * 4 + 3] = Number(entries[i]!.truncated === true)
}

export function captureRows(vectors: readonly EmbeddingVector[], expected: readonly number[], dimensions?: number) {
  const count = vectors.length
  const rows = new Float64Array(count * 4)
  const values: Values[] = []
  if (count !== expected.length) return { rows, values }
  // Keep the references so even a single-use iterator can supply the ordered reads.
  const entries: EmbeddingVector[] = []
  try {
    for (const vector of vectors) {
      const index = vector.index
      rows[entries.length * 4] = typeof index === 'number' ? index : NaN
      entries.push(vector)
    }
    coordinates(entries, rows, values)
  } catch (error) {
    // Only a throwing getter or iterator needs an intermediate verdict. If Rust
    // rejects a previous phase, submit those facts through normal settlement.
    const runtime = requireEmbeddingRuntime()
    const indexes = Float64Array.from(entries, (_, i) => rows[i * 4]!)
    if (!runtime.embeddingVectorIndexes(Float64Array.from(expected), indexes)) return { rows, values }
    if (values.length === count && dimensions !== undefined) {
      const widths = Float64Array.from(values, (_, i) => rows[i * 4 + 1]!)
      if (runtime.embeddingWidthMismatch(widths, dimensions) != null) return { rows, values }
    }
    throw error
  }
  return { rows, values }
}

// The native addon takes an owned UTF-16 buffer so it never borrows mutable JS storage.
// WASM copies typed arrays into linear memory directly.
export function words(packed: boolean, data: Uint32Array | Float64Array) {
  if (!packed) return data
  const units = new Uint16Array(data.buffer, data.byteOffset, data.byteLength / 2)
  let result = ''
  for (let start = 0; start < units.length; start += 4096) {
    result += Reflect.apply(String.fromCharCode, undefined, units.subarray(start, start + 4096))
  }
  return result
}
