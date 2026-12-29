import { EmbeddingError, type EmbeddingErrorOptions } from './errors.ts'
import type { EmbeddingBatchRequest } from './request.ts'
import type { EmbeddingBatchResult } from './result.ts'
import { requireEmbeddingRuntime } from './rust.ts'
import { captureRows, words } from './vector-facts.ts'

export function validateResult(batch: EmbeddingBatchRequest, result: EmbeddingBatchResult): void {
  const { items, dimensions, truncation } = batch
  const { rows } = captureRows(result.vectors, items.length)
  const data = new Float64Array(4 + items.length + rows.length)
  data.set([Number(dimensions !== undefined), dimensions ?? 0, Number(truncation === 'reject'), items.length])
  data.set(items.map(item => item.index), 4)
  data.set(rows, 4 + items.length)
  const flow = new (requireEmbeddingRuntime().EmbeddingFlow)()
  try {
    const issue = flow.check(words(flow.packed?.() === true, data))
    if (!issue) return
    const { message, code, options } = JSON.parse(issue) as {
      message: string; code: string; options: EmbeddingErrorOptions
    }
    throw new EmbeddingError(message, code, { provider: batch.provider, model: batch.model, ...options })
  } finally {
    flow.free?.()
  }
}
