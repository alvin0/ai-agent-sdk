export const COUNTER_KEYS = ['inputTokens', 'outputTokens', 'totalTokens', 'cacheReadTokens', 'cacheWriteTokens',
  'reasoningTokens'] as const
export type CounterKey = typeof COUNTER_KEYS[number]
export const MISSING_COUNTER = Number.NEGATIVE_INFINITY
export const validatedRows = new WeakSet<object>()

export function decodeCounters(values: Float64Array, derivedTotal = false) {
  const counters: Partial<Record<CounterKey, number>> = {}
  for (const [index, key] of COUNTER_KEYS.entries()) {
    const value = values.at(index)
    if (value === undefined || value === MISSING_COUNTER || (derivedTotal && key === 'totalTokens')) continue
    counters[key] = value
  }
  const total = values.at(2)
  if (derivedTotal && total !== undefined) counters.totalTokens = total
  const frozen = Object.freeze(counters)
  validatedRows.add(frozen)
  return frozen
}

function keysInMask(mask: number): CounterKey[] {
  return COUNTER_KEYS.filter((_, index) => (mask & (1 << index)) !== 0)
}

export function decodeUsageValidation(values: Float64Array) {
  const flags = values.at(8) ?? 0
  return Object.freeze({
    reported: decodeCounters(values, (flags & 4) !== 0),
    invalidFields: Object.freeze([...keysInMask(values.at(6) ?? 0), ...keysInMask(values.at(7) ?? 0)]),
    complete: (flags & 1) !== 0,
    overflow: (flags & 2) !== 0,
  })
}
