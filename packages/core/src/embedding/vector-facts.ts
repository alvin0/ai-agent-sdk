import type { EmbeddingVector } from './result.ts'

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

export function captureRows(vectors: readonly EmbeddingVector[], expected: number) {
  const count = vectors.length
  const rows = new Float64Array(count * 4)
  const values: Values[] = []
  if (count !== expected) return { rows, values }
  // Keep the references so even a single-use iterator can supply the ordered reads.
  const entries: EmbeddingVector[] = []
  for (const vector of vectors) {
    const index = vector.index
    rows[entries.length * 4] = typeof index === 'number' ? index : NaN
    entries.push(vector)
  }
  for (const vector of entries) {
    const offset = values.length * 4
    const data = vector.values
    values.push(data)
    const array = Array.isArray(data)
    rows[offset + 1] = array ? data.length : -1
    rows[offset + 2] = array ? scan(data) : -1
    if (!array || rows[offset + 2]! >= 0) return { rows, values }
  }
  for (let i = 0; i < entries.length; i++) rows[i * 4 + 3] = Number(entries[i]!.truncated === true)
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
