import { getRustRuntime } from '../../internal/rust-runtime/index.ts'
import type { JsonObject, JsonValue } from '../../primitives/index.ts'
import { isDetachedPlainSnapshot } from '../../primitives/snapshot.ts'
import { isCapturedOutputSchema, usesCanonicalOutputHooks } from './output-schema-capture.ts'
import type { OutputSchemaVerdict } from './output-schema-validation.ts'

const VOCABULARY = [
  'type', 'properties', 'required', 'additionalProperties', 'items', 'enum', 'const', 'minimum', 'maximum',
  'minLength', 'maxLength', 'minItems', 'maxItems', 'object', 'array', 'string', 'number', 'integer', 'boolean',
  'null', '$schema', '$id', 'title', 'description', 'default', 'examples', '$comment', 'deprecated', 'readOnly',
  'writeOnly',
] as const

const MAX_DEPTH = 64
const MAX_NODES = 131_072
const TAG = { null: 0, false: 1, true: 2, number: 3, string: 4, array: 5, object: 6 } as const
const VERDICTS = ['valid', 'invalid', 'unsupported'] as const
const stringIterator = String.prototype[Symbol.iterator]
const arrayIterator = Array.prototype[Symbol.iterator]
const arrayMap = Array.prototype.map
const arraySort = Array.prototype.sort
const arraySpecies = Object.getOwnPropertyDescriptor(Array, Symbol.species)?.get

interface CapturedTree {
  readonly words: Float64Array
  readonly strings: ReadonlyMap<string, number>
}
const schemas = new WeakMap<JsonObject, CapturedTree>()

/** Rust receives only tags, scalar facts, and per-check string identity tokens.
 * The host retains tool inputs, values, rejection messages, and result receipts. */
export function capturedOutputVerdict(schema: JsonValue, value: JsonValue): OutputSchemaVerdict | undefined {
  const validate = getRustRuntime()?.validateCapturedOutputSchema
  if (validate === undefined || !isCapturedOutputSchema(schema) || !isCaptureEligible(value)) return undefined
  const compiled = schemaTree(schema)
  if (compiled === undefined) return undefined
  const data = new PackedTree(new Map(compiled.strings))
  if (!data.append(value, 0)) return undefined
  return VERDICTS[validate(compiled.words, Float64Array.from(data.words))]
}

function isCaptureEligible(value: JsonValue): boolean {
  return (typeof value !== 'object' || value === null || isDetachedPlainSnapshot(value)) && usesCanonicalTrees()
}

function usesCanonicalTrees(): boolean {
  // Legacy enum equality can call overridden JSON hooks and array/string iterators.
  return usesCanonicalOutputHooks() && String.prototype[Symbol.iterator] === stringIterator
    && Array.prototype[Symbol.iterator] === arrayIterator && Array.prototype.map === arrayMap
    && Array.prototype.sort === arraySort && Array.prototype.constructor === Array
    && Object.getOwnPropertyDescriptor(Array, Symbol.species)?.get === arraySpecies
}

function schemaTree(schema: JsonObject): CapturedTree | undefined {
  const previous = schemas.get(schema)
  if (previous !== undefined) return previous
  const strings = new Map<string, number>(VOCABULARY.map((entry, index) => [entry, index + 1]))
  const tree = new PackedTree(strings)
  if (!tree.append(schema, 0)) return undefined
  const captured = { words: Float64Array.from(tree.words), strings }
  schemas.set(schema, captured)
  return captured
}

class PackedTree {
  readonly words: number[] = []
  private nodes = 0

  constructor(private readonly strings: Map<string, number>) {}

  append(value: JsonValue, depth: number): boolean {
    if (++this.nodes > MAX_NODES || depth > MAX_DEPTH) return false
    return this.appendValue(value, depth)
  }

  private appendValue(value: JsonValue, depth: number): boolean {
    if (value === null) this.words.push(TAG.null)
    else if (typeof value === 'boolean') this.words.push(value ? TAG.true : TAG.false)
    else if (typeof value === 'number') {
      if (!Number.isFinite(value)) return false
      this.words.push(TAG.number, value)
    } else if (typeof value === 'string') {
      this.words.push(TAG.string, this.token(value), [...value].length)
    } else if (typeof value === 'object') {
      return Array.isArray(value) ? this.appendArray(value, depth) : this.appendObject(value as JsonObject, depth)
    } else return false
    return true
  }

  private token(value: string): number {
    const known = this.strings.get(value)
    if (known !== undefined) return known
    const next = this.strings.size + 1
    this.strings.set(value, next)
    return next
  }

  private appendArray(values: readonly JsonValue[], depth: number): boolean {
    this.words.push(TAG.array, values.length)
    for (const value of values) if (!this.append(value, depth + 1)) return false
    return true
  }

  private appendObject(value: JsonObject, depth: number): boolean {
    const fields = Object.entries(value)
    this.words.push(TAG.object, fields.length)
    for (const [key, child] of fields) {
      this.words.push(this.token(key))
      if (!this.append(child, depth + 1)) return false
    }
    return true
  }
}
