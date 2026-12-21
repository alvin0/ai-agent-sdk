import type { JsonValue } from '../../primitives/index.ts'

export function canonicalJson(value: JsonValue): string | undefined {
  return JSON.stringify(canonical(value))
}

function canonical(value: JsonValue): JsonValue {
  if (Array.isArray(value)) return value.map(canonical)
  if (typeof value !== 'object' || value === null) return value
  return Object.fromEntries(Object.keys(value).sort().map(key => [key, canonical((value as Record<string,
    JsonValue>)[key]!)]))
}
