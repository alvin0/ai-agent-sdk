import type { JsonObject } from '../../primitives/json.ts'
import type { JsonSnapshotLimits } from '../../primitives/json-snapshot.ts'
import { descriptor, scalarFacts } from '../../primitives/graph-flags.ts'
import { requireToolRuntime } from './rust-tool.ts'

// Captured at load. The pass keeps its path in linked entries, so code that
// changes a built-in prototype later can't alter the facts.
const { getOwnPropertyDescriptor, getPrototypeOf, prototype, create, freeze } = Object
const { isSafeInteger } = Number
const { isArray } = Array
const { ownKeys } = Reflect
const { stringify } = JSON
const Bytes = Uint8Array
const encoder = new TextEncoder()
const encode = encoder.encodeInto.bind(encoder)
const scratch = new Bytes(4096)
const stopped = Symbol()

// Schema code never gets the buffer. Only a text that doesn't fit allocates.
function byteLength(text: string): number {
  const { read, written } = encode(text, scratch)
  return read === text.length ? written : encode(text, new Bytes(text.length * 3)).written
}

interface Entry { readonly owner: object; readonly outer: Entry | undefined }

/**
 * Copy own data without running accessors or toJSON. One pass in JS, because
 * each property would cost a crossing. Rust supplies the limits and `stops`,
 * the facts that end the pass, and decides on the result: six maxima, the
 * facts, whether the pass ended early, then the copy or a thrown value.
 */
class Capture {
  readonly most = [0, 0, 0, 0, 0, 0]
  found = 0
  private path: Entry | undefined

  constructor(private readonly limits: readonly number[], private readonly stops: number) {}

  run(source: unknown): unknown {
    const copy = this.visit(source, 0)
    this.count(5, byteLength(stringify(copy)))
    return copy
  }

  private note(flag: number) {
    this.found |= flag
    if (flag & this.stops) throw stopped
  }

  private count(kind: number, observed: number) {
    if (observed > this.most[kind]!) this.most[kind] = observed
    if (observed > this.limits[kind]!) throw stopped
  }

  private read(owner: object, key: PropertyKey): unknown {
    const slot = getOwnPropertyDescriptor(owner, key)
    if (!slot) this.note(descriptor.missing)
    else if ('value' in slot) return slot.value
    else this.note(descriptor.accessor)
    return undefined
  }

  private visit(input: unknown, depth: number): unknown {
    this.count(0, this.most[0]! + 1)
    this.count(1, depth)
    if (typeof input === 'object') return input === null ? input : this.container(input, depth + 1)
    if (typeof input !== 'number') this.note(scalarFacts(input))
    else if (input - input !== 0) this.note(descriptor.nonFinite)
    return input
  }

  private container(input: object, depth: number) {
    const array = isArray(input)
    const parent: unknown = array ? null : getPrototypeOf(input)
    if (parent !== null && parent !== prototype) this.note(descriptor.exotic)
    const outer = this.path
    for (let entry = outer; entry; entry = entry.outer) if (entry.owner === input) this.note(descriptor.ancestor)
    this.path = { owner: input, outer }
    const copy = array ? this.list(input, depth) : this.record(input, depth)
    this.path = outer
    return freeze(copy)
  }

  private list(input: object, depth: number) {
    const length = this.read(input, 'length') as number
    if (!isSafeInteger(length) || length < 0) this.note(descriptor.nonIndexLength)
    this.count(2, length)
    const copy: unknown[] = []
    for (let index = 0; index < length; index++) copy[index] = this.visit(this.read(input, index), depth)
    return copy
  }

  private record(input: object, depth: number) {
    const keys = ownKeys(input) as string[]
    for (let index = 0; index < keys.length; index++) {
      if (typeof keys[index] === 'symbol') this.note(descriptor.symbolKey)
    }
    this.count(3, keys.length)
    const fields = create(null) as Record<string, unknown>
    for (let index = 0; index < keys.length; index++) {
      const key = keys[index]!
      this.count(4, byteLength(key))
      fields[key] = this.visit(this.read(input, key), depth)
    }
    return fields
  }
}

function capture(source: unknown, stops: number, ...limits: number[]): unknown[] {
  const pass = new Capture(limits, stops)
  let value: unknown
  let thrown = false
  try {
    value = pass.run(source)
  } catch (error) {
    value = error
    thrown = true
  }
  const { most, found } = pass
  return [most[0], most[1], most[2], most[3], most[4], most[5], found, value === stopped, thrown, value]
}

export const reflection = { capture }

export function snapshotToolSchema(value: unknown, limits?: JsonSnapshotLimits): Readonly<JsonObject> {
  const args = ['toolSchema', [value, limits], reflection]
  return requireToolRuntime().coreJsGlue('hostHelpers', args) as Readonly<JsonObject>
}
