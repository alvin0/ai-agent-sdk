import type { EmbeddingContentPart, EmbeddingItem } from '../../embedding/request.ts'
import { requireEmbeddingRuntime } from '../../embedding/rust.ts'
import { embeddingFault } from './input-host.ts'

function malformed(tag: number, index = -1): never {
  const shape = new Uint8Array(index + 2).fill(1)
  shape[index + 1] = tag
  throw embeddingFault(JSON.parse(requireEmbeddingRuntime().embeddingInputFault(shape)))
}

function parts(value: unknown, index: number): readonly EmbeddingContentPart[] {
  if (typeof value === 'string') return [{ type: 'text', text: value }]
  if (!Array.isArray(value)) return malformed(3, index)
  const result: EmbeddingContentPart[] = []
  for (const part of value as readonly EmbeddingContentPart[]) {
    if (part === null || typeof part !== 'object' || part.type !== 'text' || typeof part.text !== 'string') {
      return malformed(4, index)
    }
    result.push(Object.freeze({ type: 'text', text: part.text }))
  }
  return Object.freeze(result)
}

export function captureEmbeddingItems(values: unknown): readonly EmbeddingItem[] {
  if (!Array.isArray(values)) return malformed(0)
  return Array.from(values, (value: unknown, index) => ({ index, contentParts: parts(value, index) }))
}
