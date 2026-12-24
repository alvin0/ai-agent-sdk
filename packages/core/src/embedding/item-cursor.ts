import type { PreparedEmbeddingCall } from './adapter.ts'
import type { EmbeddingItem } from './request.ts'

// The validation cursor captures each value before observing its done flag.
function* observations<T>(values: readonly T[]): Iterable<T> {
  const iterator = values[Symbol.iterator]()
  for (;;) {
    const record = iterator.next()
    const value = record.value
    if (record.done) return
    yield value as T
  }
}

function textOf(item: EmbeddingItem): string {
  let text = ''
  for (const part of observations(item.contentParts)) {
    if (part.type === 'text') text += ''.concat(part.text)
  }
  return text
}

function factOf(item: EmbeddingItem, prepared?: PreparedEmbeddingCall): number {
  if (prepared) return Number(prepared.limits.estimateTokens(textOf(item)))
  return item.contentParts.length === 0 ? 0 : textOf(item).length
}

/**
 * Read the text length or the caller's token estimate of each item in one pass.
 * Rust answers for each fact. The index getter is observable, so it runs only
 * for an item that Rust rejects, before the next item is read.
 */
export function scanItems(
  items: readonly EmbeddingItem[], rejects: (fact: number) => boolean, prepared?: PreparedEmbeddingCall,
): number[] {
  const indexes: number[] = []
  for (const item of observations(items)) {
    if (rejects(factOf(item, prepared))) indexes.push(item.index)
  }
  return indexes
}
