import type { JsonValue } from '../../primitives/index.ts'
import { getRustRuntime } from '../../internal/rust-runtime/index.ts'

const capturedLocators = new WeakSet<object>()

export function markCapturedLocator(locator: JsonValue): JsonValue {
  if (locator !== null && typeof locator === 'object') capturedLocators.add(locator)
  return locator
}

// Captured locators contain only bounded, own JSON data. Revision equality for
// other values retains the host's existing accessor, proxy and cycle semantics.
function isCaptured(value: JsonValue | undefined): value is JsonValue {
  if (value === undefined) return false
  if (value === null || typeof value !== 'object') return true
  return capturedLocators.has(value)
}

const Tag = { null: 0, boolean: 1, number: 2, string: 3, array: 4, object: 5, key: 6 } as const

function stringId(strings: Map<string, number>, value: string): number {
  const known = strings.get(value)
  if (known !== undefined) return known
  const id = strings.size
  strings.set(value, id)
  return id
}

function encodeChildren(words: number[], value: object, strings: Map<string, number>): void {
  if (Array.isArray(value)) {
    words.push(Tag.array, value.length)
    for (let index = 0; index < value.length; index++) encodeRevision(words, value[index] as JsonValue, strings)
  } else {
    const record = value as Readonly<Record<string, JsonValue>>
    const keys = Object.keys(record).sort()
    words.push(Tag.object, keys.length)
    for (const key of keys) {
      words.push(Tag.key, stringId(strings, key))
      encodeRevision(words, record[key]!, strings)
    }
  }
}

function encodeRevision(words: number[], value: JsonValue, strings: Map<string, number>): void {
  if (value === null) words.push(Tag.null, 0)
  else if (typeof value === 'boolean') words.push(Tag.boolean, Number(value))
  else if (typeof value === 'number') words.push(Tag.number, value)
  else if (typeof value === 'string') words.push(Tag.string, stringId(strings, value))
  else encodeChildren(words, value, strings)
}

export function sameCapturedLocator(left: JsonValue | undefined, right: JsonValue | undefined): boolean | undefined {
  if (Object.is(left, right)) return true
  const runtime = getRustRuntime()
  if (runtime === undefined || !isCaptured(left) || !isCaptured(right)) return undefined
  try {
    const strings = new Map<string, number>()
    const words: number[] = []
    encodeRevision(words, left, strings)
    const split = words.length
    encodeRevision(words, right, strings)
    return runtime.skillLocatorRevisionsEqual(Float64Array.from(words), split)
  } catch {
    return false
  }
}
