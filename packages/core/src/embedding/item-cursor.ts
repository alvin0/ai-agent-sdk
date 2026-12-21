import type { EmbeddingItem } from './request.ts'

// The validation cursor captures each value before observing its done flag.
export function* observations<T>(values: readonly T[]): Iterable<T> {
  const iterator = values[Symbol.iterator]()
  for (;;) {
    const record = iterator.next()
    const value = record.value
    if (record.done) return
    yield value as T
  }
}

export function textOf(item: EmbeddingItem): string {
  let text = ''
  for (const part of observations(item.contentParts)) {
    if (part.type === 'text') text += ''.concat(part.text)
  }
  return text
}
