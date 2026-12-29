import { EmbeddingError, type EmbeddingErrorOptions } from './errors.ts'
import type { EmbeddingBatchRequest } from './request.ts'
import type { EmbeddingBatchResult, EmbeddingVector } from './result.ts'
import { requireEmbeddingRuntime } from './rust.ts'
import { scan, words } from './vector-facts.ts'

type Check = (items?: () => number[]) => void

function indexOf(item: { readonly index: number }) {
  const index = item.index
  return typeof index === 'number' ? index : NaN
}

// A throwing iterator ends the packet early. Only a valid prefix can propagate its exception.
function indexes(result: EmbeddingBatchResult, expected: Float64Array, rows: Float64Array, check: Check) {
  const seen: number[] = []
  try {
    for (const vector of result.vectors) {
      const offset = seen.length * 4
      const index = indexOf(vector)
      seen.push(index)
      rows[offset] = index
      rows[offset + 2] = -1
    }
  } catch (error) {
    if (!requireEmbeddingRuntime().embeddingVectorIndexes(expected, Float64Array.from(seen))) check()
    throw error
  }
  check()
}

function values(result: EmbeddingBatchResult, rows: Float64Array, check: Check) {
  let offset = 0
  for (const vector of result.vectors) {
    const array = Array.isArray(vector.values)
    const invalid = array ? scan(vector.values) : -1
    rows[offset + 1] = array ? 0 : -1
    rows[offset + 2] = invalid
    if (!array || invalid >= 0) check(() => [vector.index])
    offset += 4
  }
}

function widths(result: EmbeddingBatchResult, rows: Float64Array, expected: number, check: Check) {
  let offset = 0
  for (const vector of result.vectors) {
    const width = vector.values.length
    rows[offset + 1] = width
    if (width !== expected) {
      void vector.values.length
      check(() => [vector.index])
    }
    offset += 4
  }
}

function truncations(result: EmbeddingBatchResult, rows: Float64Array, check: Check) {
  const reported: EmbeddingVector[] = []
  result.vectors.forEach((vector, offset) => {
    const truncated = vector.truncated === true
    rows[offset * 4 + 3] = Number(truncated)
    if (truncated) reported.push(vector)
  })
  check(() => reported.map(vector => vector.index))
}

// The standalone validator exposes separate reads for each phase. The model handle
// already owns a captured reply and submits all these fields together.
export function validateResult(batch: EmbeddingBatchRequest, result: EmbeddingBatchResult): void {
  const count = result.vectors.length
  const size = batch.items.length
  const data = new Float64Array(4 + size + count * 4)
  data[3] = size
  const rows = data.subarray(4 + size)
  const flow = new (requireEmbeddingRuntime().EmbeddingFlow)()
  const check: Check = items => {
    const issue = flow.check(words(flow.packed?.() === true, data))
    if (!issue) return
    const { message, code, options } = JSON.parse(issue) as {
      message: string; code: string; options: EmbeddingErrorOptions
    }
    const { provider, model } = batch
    const indexes = items ? { itemIndexes: items() } : {}
    throw new EmbeddingError(message, code, { provider, model, ...options, ...indexes })
  }
  try {
    if (count !== size) {
      void result.vectors.length
      void batch.items.length
      check()
    }
    const expected = Float64Array.from(batch.items, indexOf)
    data.set(expected, 4)
    indexes(result, expected, rows, check)
    values(result, rows, check)
    const dimensions = batch.dimensions
    if (dimensions !== undefined) {
      data.set([1, dimensions])
      widths(result, rows, dimensions, check)
    }
    if (batch.truncation === 'reject') {
      data[2] = 1
      truncations(result, rows, check)
    }
  } finally {
    flow.free?.()
  }
}
