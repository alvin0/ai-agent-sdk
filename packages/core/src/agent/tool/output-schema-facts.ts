import type { JsonValue } from '../../primitives/index.ts'

export type SchemaNode = { readonly [key: string]: JsonValue }

export const ANNOTATIONS = new Set(['$schema', '$id', 'title', 'description', 'default', 'examples', '$comment',
  'deprecated', 'readOnly', 'writeOnly'])
export const KEYWORDS = new Set([
  'type', 'properties', 'required', 'additionalProperties', 'items', 'enum', 'const',
  'minimum', 'maximum', 'minLength', 'maxLength', 'minItems', 'maxItems',
])
export const NUMERIC_KEYWORDS = ['minimum', 'maximum', 'minLength', 'maxLength', 'minItems', 'maxItems'] as const
export const TYPES = new Set(['object', 'array', 'string', 'number', 'integer', 'boolean', 'null'])

export function isSchemaObject(value: JsonValue): value is SchemaNode {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

export function canonicalJson(value: JsonValue): string | undefined {
  return JSON.stringify(canonical(value))
}

function canonical(value: JsonValue): JsonValue {
  if (Array.isArray(value)) return value.map(canonical)
  if (typeof value !== 'object' || value === null) return value
  return Object.fromEntries(Object.keys(value).sort().map(key => [key, canonical((value as Record<string,
    JsonValue>)[key]!)]))
}
