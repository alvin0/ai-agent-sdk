import type { JsonObject, JsonValue } from '../../primitives/json.ts'
import type { JsonSnapshotLimits } from '../../primitives/json-snapshot.ts'
import { toolContract } from '../../internal/rust-host/tool-host-contract.ts'
import { requireToolRuntime } from './rust-tool.ts'

// encodeInto never exposes the buffer to schema code. Long inputs take the
// allocating path only when they cannot fit, including split surrogate pairs.
const scratch = new Uint8Array(4096)
function byteLength(text: string): number {
  const { read, written } = encoder.encodeInto(text, scratch)
  return read === text.length ? written : encoder.encode(text).byteLength
}

const stop = Symbol()
const { stringify, parse } = JSON
const encoder = new TextEncoder()
const { getOwnPropertyDescriptor, getPrototypeOf, create, freeze } = Object
const { ownKeys } = Reflect
const limitOrder = ['maxNodes', 'maxDepth', 'maxArrayItems', 'maxObjectFields', 'maxKeyBytes', 'maxBytes'] as const

type Publication = { kind: 'publish'; snapshotOutput: boolean; markControl: boolean }
type Verdict = Publication | { kind: 'rethrow' | 'definition' } | { kind: 'schema'; message: string }
type Definition = { facts: Uint32Array; invalid(): Error; output: boolean; control: boolean }

export function snapshotToolSchema(value: unknown, limits?: JsonSnapshotLimits): Readonly<JsonObject> {
  return captureSchema(value, limits).snapshot
}

/** Collect descriptor and size facts without invoking a schema's accessors or toJSON. */
export function captureSchema(value: unknown, limits?: JsonSnapshotLimits, behavior?: Definition) {
  const { schema } = toolContract()
  const maximum = limits === undefined ? schema.bounds : limitOrder.map(name => limits[name])
  // Fixed-width receipt shared with tool::definition::schema_receipt.
  const facts = behavior?.facts ?? new Uint32Array(12)
  facts[0] = behavior ? 10 : 9
  function observe(tag: number): never {
    facts[7] = tag
    throw stop
  }
  const ancestors = new Set<object>()
  let nodes = 0
  const record = (kind: number, observed: number) => {
    const slot = kind + 1
    if (observed > facts[slot]!) facts[slot] = Math.min(observed, 0xffff_ffff)
    // Bound the host walk before reading any further descriptors. Rust classifies the collected facts.
    if (observed > maximum[kind]!) observe(9)
  }

  function read(source: object, key: string): unknown {
    const descriptor = getOwnPropertyDescriptor(source, key)
    if (!descriptor) observe(1)
    else if (!('value' in descriptor)) observe(2)
    return descriptor!.value
  }

  function visit(input: unknown, depth: number): JsonValue {
    record(0, ++nodes)
    record(1, depth)
    if (input === null || typeof input === 'boolean' || typeof input === 'string') return input
    if (typeof input === 'number') {
      if (!Number.isFinite(input)) observe(3)
      return input
    }
    if (typeof input !== 'object') observe(4)
    const array = Array.isArray(input)
    if (!array) {
      const prototype = getPrototypeOf(input)
      if (prototype !== null && prototype !== Object.prototype) observe(5)
    }
    if (ancestors.has(input)) observe(6)
    ancestors.add(input)
    let result: JsonValue
    if (array) {
      const count = read(input, 'length') as number
      if (!Number.isSafeInteger(count) || count < 0) observe(7)
      record(2, count)
      const values: JsonValue[] = []
      for (let index = 0; index < count; index++) values.push(visit(read(input, String(index)), depth + 1))
      result = freeze(values)
    } else {
      const keys = ownKeys(input)
      if (keys.some(key => typeof key === 'symbol')) observe(8)
      record(3, keys.length)
      const fields = create(null) as Record<string, JsonValue>
      for (const key of keys as string[]) {
        record(4, byteLength(key))
        fields[key] = visit(read(input, key), depth + 1)
      }
      result = freeze(fields)
    }
    ancestors.delete(input)
    return result
  }

  let snapshot: JsonValue | undefined
  let failure: { error: unknown } | undefined
  try {
    snapshot = visit(value, 0)
    record(5, byteLength(stringify(snapshot)))
    // Pack independent observations in the existing root word. Rust reads
    // these bits before validating descriptors or returning a publication.
    facts[8] = Number(typeof snapshot === 'object') | Number(snapshot === null) << 1 | Number(Array.isArray(snapshot)) << 2
  } catch (error) {
    failure = { error }
  }
  facts[8] = facts[8]! | Number(behavior?.output === true) << 3 | Number(behavior?.control === true) << 4
    | Number(failure !== undefined) << 5
  const verdict = parse(requireToolRuntime().toolSchemaFacts(facts)) as Verdict
  switch (verdict.kind) {
    case 'definition': throw behavior!.invalid()
    case 'schema': throw new TypeError(verdict.message)
    case 'rethrow': throw failure!.error
    case 'publish': return { snapshot: snapshot as Readonly<JsonObject>, verdict }
  }
}
