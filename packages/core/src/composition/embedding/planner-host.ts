import { estimateTokens as defaultEstimate, estimateTokensFromBytes, type ResolvedEmbeddingBatchLimits } from '../../embedding/limits.ts'
import type { EmbeddingItem } from '../../embedding/request.ts'
import { requireEmbeddingRuntime } from '../../embedding/rust.ts'
import { compositionPolicy, scalar } from '../../internal/rust-host/composition.ts'
import type { EmbeddingBatchPlan } from './planner.ts'

export const encoder = new TextEncoder()
// Reuse one bounded host buffer. encodeInto never retains the destination.
const scratch = new Uint8Array(4096)
export function measureEmbeddingBytes(items: readonly EmbeddingItem[], start: number, end: number): Uint8Array {
  const result = new Uint8Array((end - start) * Uint32Array.BYTES_PER_ELEMENT)
  const words = new DataView(result.buffer)
  for (let index = start; index < end; index++) {
    const parts = items[index]!.contentParts
    const text = parts.length === 1 ? parts[0]!.text : parts.map(part => part.text).join('')
    const size = text.length * 3 <= scratch.length ? encoder.encodeInto(text, scratch).written : encoder.encode(text).length
    words.setUint32((index - start) * Uint32Array.BYTES_PER_ELEMENT, size, true)
  }
  return result
}
export function measureEmbeddingItem(item: EmbeddingItem, estimateTokens: (text: string) => number) {
  const text = item.contentParts.map(part => part.text).join('')
  const tokens = estimateTokens === defaultEstimate ? undefined : estimateTokens(text)
  const bytes = encoder.encode(text).byteLength
  return { tokens: estimateTokens === defaultEstimate ? estimateTokensFromBytes(bytes) : tokens!, bytes }
}

export function* planBatches(items: Iterable<EmbeddingItem>, limits: ResolvedEmbeddingBatchLimits): Generator<EmbeddingBatchPlan> {
  const bounds = compositionPolicy<[number, number, number]>('embeddingPlannerBounds', null,
    key => scalar(limits[key as 'maxItems']))
  const estimateTokens = limits.estimateTokens
  const planner = new (requireEmbeddingRuntime().EmbeddingBatchPlanner)(...bounds)
  let batchIndex = 0
  let batch: EmbeddingItem[] = []
  const result = (closed: boolean): EmbeddingBatchPlan => {
    const [estimatedTokens, bytes] = planner.totals(closed)
    return { batchIndex: batchIndex++, items: batch, estimatedTokens: estimatedTokens!, bytes: bytes! }
  }
  try {
    for (const item of items) {
      const { tokens, bytes } = measureEmbeddingItem(item, estimateTokens)
      if (planner.offer(tokens, bytes)) {
        yield result(true)
        batch = []
      }
      batch.push(item)
    }
    if (batch.length !== 0) yield result(false)
  } finally { planner.free?.() }
}
