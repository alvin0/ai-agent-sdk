import type { EmbeddingItem } from '../../embedding/request.ts'
import { requireRustRuntime } from '../../internal/rust-runtime/index.ts'
import { embeddingFault } from './input-host.ts'

export function captureEmbeddingItems(values: unknown): readonly EmbeddingItem[] {
  return requireRustRuntime().coreJsGlue('compositionEmbeddingInput',
    ['items', values, embeddingFault]) as readonly EmbeddingItem[]
}
