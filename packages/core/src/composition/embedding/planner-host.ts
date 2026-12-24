import { estimateTokens as defaultEstimate, estimateTokensFromBytes,
  type ResolvedEmbeddingBatchLimits } from '../../embedding/limits.ts'
import type { EmbeddingItem } from '../../embedding/request.ts'
import { requireEmbeddingRuntime } from '../../embedding/rust.ts'
import { compositionPolicy, scalar } from '../../internal/rust-host/composition.ts'
import type { EmbeddingBatchPlan } from './planner.ts'

import { effectReceipt } from '../../internal/rust-host/run-effect-binding.ts'
export const encoder = new TextEncoder()
export const scratch = new Uint8Array(4096)
const host = { encoder, defaultEstimate, estimateTokensFromBytes }
export function measureEmbeddingItem(item: EmbeddingItem, estimateTokens: (text: string) => number) {
  return effectReceipt<{ tokens: number; bytes: number }>('embedding', 'measureItem', host, item, estimateTokens)
}

type Planner = {
  offer(item: EmbeddingItem): EmbeddingBatchPlan | undefined
  resume(item: EmbeddingItem): void
  finish(): EmbeddingBatchPlan | undefined
}
export function* planBatches(items: Iterable<EmbeddingItem>,
  limits: ResolvedEmbeddingBatchLimits): Generator<EmbeddingBatchPlan> {
  const bounds = compositionPolicy<[number, number, number]>('embeddingPlannerBounds', null,
    key => scalar(limits[key as 'maxItems']))
  const estimate = limits.estimateTokens
  const planner = new (requireEmbeddingRuntime().EmbeddingBatchPlanner)(...bounds)
  try {
    const port = effectReceipt<Planner>('embedding', 'planner', { host, estimate, planner })
    for (const item of items) {
      const batch = port.offer(item)
      if (batch !== undefined) {
        yield batch
        port.resume(item)
      }
    }
    const last = port.finish()
    if (last !== undefined) yield last
  } finally { planner.free?.() }
}
