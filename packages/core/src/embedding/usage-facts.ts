type CounterKey = 'inputTokens' | 'totalTokens'

export function embeddingUsageSource(value: unknown): Readonly<Record<string, unknown>> {
  return typeof value === 'object' && value !== null ? value as Readonly<Record<string, unknown>> : {}
}

export function readEmbeddingCounter(source: Readonly<Record<string, unknown>>,
  key: CounterKey): { value?: unknown; unreadable: boolean } {
  try {
    return { value: Reflect.get(source, key), unreadable: false }
  } catch {
    return { unreadable: true }
  }
}

/** NaN distinguishes unreadable and nonnumeric fields from absent fields. */
export function embeddingCounterFact(source: Readonly<Record<string, unknown>>, key: CounterKey): number | undefined {
  const read = readEmbeddingCounter(source, key)
  if (read.unreadable) return Number.NaN
  return read.value === undefined || typeof read.value === 'number' ? read.value : Number.NaN
}
