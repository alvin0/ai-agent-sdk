import { getRustRuntime } from '../../internal/rust-runtime/index.ts'
import type { JsonObject, JsonValue } from '../../primitives/index.ts'
import { ANNOTATIONS, canonicalJson, isSchemaObject, KEYWORDS, NUMERIC_KEYWORDS, TYPES } from './output-schema-facts.ts'

const captured = new WeakSet<object>()
const supported = new WeakMap<object, boolean>()
const stringify = JSON.stringify

const Fact = { Node: 0, Unknown: 1, Number: 2, Types: 3, Enum: 4, Required: 5 } as const

/** The snapshot supplied by defineTool is immutable and carries no accessors. */
export function markCapturedOutputSchema(schema: JsonObject): void { captured.add(schema) }

export function isCapturedOutputSchema(schema: JsonValue): schema is JsonObject {
  return isSchemaObject(schema) && captured.has(schema)
}

export function usesCanonicalOutputHooks(): boolean {
  return JSON.stringify === stringify && !Object.hasOwn(Object.prototype, 'toJSON')
    && !Object.hasOwn(Array.prototype, 'toJSON')
}

export function capturedSchemaSupport(schema: JsonValue): boolean | undefined {
  const runtime = getRustRuntime()
  if (runtime === undefined || !isCapturedOutputSchema(schema)) return undefined
  // Enum canonicalization exposes the host's JSON hooks. Those can change the
  // supported subset or throw between calls even for a frozen schema.
  if (!usesCanonicalOutputHooks()) return undefined
  const previous = supported.get(schema)
  if (previous !== undefined) return previous
  const facts: number[] = []
  captureNode(schema, facts)
  const verdict = runtime.outputSchemaSupportedFacts(Float64Array.from(facts))
  supported.set(schema, verdict)
  return verdict
}

function captureNode(node: JsonValue, facts: number[]): void {
  if (typeof node === 'boolean') { facts.push(Fact.Node, 1, 0); return }
  if (!isSchemaObject(node)) { facts.push(Fact.Node, 0, 0); return }
  facts.push(Fact.Node, 2, 0)
  for (const [key, entry] of Object.entries(node)) captureEntry(key, entry, facts)
}

function captureEntry(key: string, entry: JsonValue, facts: number[]): void {
  if (ANNOTATIONS.has(key)) return
  if (!KEYWORDS.has(key)) { facts.push(Fact.Unknown, 0, 0); return }
  if ((NUMERIC_KEYWORDS as readonly string[]).includes(key)) {
    const integral = key === 'minimum' || key === 'maximum' ? 0 : 1
    facts.push(Fact.Number, integral, typeof entry === 'number' ? entry : NaN)
    return
  }
  captureShape(key, entry, facts)
}

function captureShape(key: string, entry: JsonValue, facts: number[]): void {
  switch (key) {
    case 'type': captureTypes(entry, facts); return
    case 'required': captureRequired(entry, facts); return
    case 'enum': captureEnum(entry, facts); return
    case 'items': case 'additionalProperties': captureNode(entry, facts); return
    case 'properties':
      if (isSchemaObject(entry)) for (const value of Object.values(entry)) captureNode(value, facts)
      else facts.push(Fact.Unknown, 0, 0)
      return
    default: return
  }
}

function captureTypes(entry: JsonValue, facts: number[]): void {
  const types = Array.isArray(entry) ? entry : [entry]
  const recognized = types.every(type => typeof type === 'string' && TYPES.has(type))
  facts.push(Fact.Types, types.length, recognized ? new Set(types).size : -1)
}

function captureRequired(entry: JsonValue, facts: number[]): void {
  if (!Array.isArray(entry)) { facts.push(Fact.Required, -1, -1); return }
  const strings = entry.every(value => typeof value === 'string')
  facts.push(Fact.Required, entry.length, strings ? new Set(entry).size : -1)
}

function captureEnum(entry: JsonValue, facts: number[]): void {
  if (!Array.isArray(entry)) { facts.push(Fact.Enum, -1, -1); return }
  facts.push(Fact.Enum, entry.length, new Set(entry.map(canonicalJson)).size)
}
