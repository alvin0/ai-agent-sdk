import { hostBatch } from './host-batch.ts'
import { deepFreeze } from '../../primitives/freeze.ts'

/** A lossless JSON snapshot for plain acyclic input. Undefined array slots
 * encode as null. Actual null in an array, holes and undefined object fields
 * take the live path. Never inspect an object without a proxy detector. */
type Builtins = Partial<Record<'process', {
  getBuiltinModule?(name: string): { types?: { isProxy(value: unknown): boolean } }
}>>
function proxyDetector() {
  // Some Edge runtimes expose a process shim that throws on Node API access.
  if ('EdgeRuntime' in globalThis) return undefined
  try { return (globalThis as Builtins).process?.getBuiltinModule?.('util')?.types?.isProxy }
  catch { return undefined }
}
export const isProxy = proxyDetector()

type Walk = { dictionaries?: boolean; seen: Set<object>; json?: boolean; nested?: string | null | undefined }
const refused = Symbol()

function plainScalar(value: unknown): boolean {
  if (typeof value === 'number') return Number.isFinite(value) && !Object.is(value, -0)
  return typeof value === 'string' || typeof value === 'boolean'
}

function plainPrototype(value: object, array: boolean, flat: boolean, dictionaries?: boolean): boolean {
  if (array && flat) return false
  const prototype: unknown = Object.getPrototypeOf(value)
  const dictionary = (flat || dictionaries) && prototype === null
  if (prototype !== (array ? Array.prototype : Object.prototype) && !dictionary) return false
  return !('toJSON' in value)
}

function ownItem(value: object, key: string | symbol, index?: string): unknown {
  if (typeof key !== 'string' || (index !== undefined && key !== index)) return refused
  const field = Object.getOwnPropertyDescriptor(value, key)
  return field?.enumerable && 'value' in field ? field.value : refused
}

const readable = (value: object) => !!isProxy && !isProxy(value)

function acceptsNull(walk: Walk, value: unknown) {
  return walk.nested !== undefined || (walk.json === true && value === null)
}

// A flat record can contain null or undefined scalar slots and one declared
// subrecord. JSON snapshots require a stricter, lossless representation.
function plain(value: unknown, depth: number, walk: Walk): boolean {
  const { seen, nested } = walk
  if (value == null) return acceptsNull(walk, value)
  if (typeof value !== 'object') return plainScalar(value)
  if (!value || !readable(value) || seen.has(value) || depth > 32) return false
  seen.add(value)
  const array = Array.isArray(value)
  return plainPrototype(value, array, nested !== undefined, walk.dictionaries)
    && (array ? plainArray(value, depth, walk) : plainFields(value, depth, walk))
}

function plainArray(value: readonly unknown[], depth: number, walk: Walk): boolean {
  const keys = Reflect.ownKeys(value)
  if (keys.length !== value.length + 1) return false
  for (let i = 0; i < keys.length; i++) {
    const key = keys[i]!
    if (key === 'length') continue
    const item = ownItem(value, key, String(i))
    if ((walk.json || item !== undefined) && (item === refused || !plain(item, depth + 1, walk))) return false
  }
  return true
}

function plainFields(value: object, depth: number, walk: Walk): boolean {
  const { nested } = walk
  for (const key of Reflect.ownKeys(value)) {
    const item = ownItem(value, key)
    const opens = item !== null && typeof item === 'object'
    if (item === refused || (nested !== undefined && opens && (depth || key !== nested))) return false
    if (!plain(item, depth + 1, walk)) return false
  }
  return true
}

export function flatRecord(value: object, nested: string): boolean {
  return plain(value, 0, { seen: new Set(), nested })
}

// A named projection permits nullable scalars and omitted undefined fields.
// Fall back if a missing field might instead be supplied by the prototype.
export function snapshotPlain(value: unknown, fields?: string[]): string | undefined {
  const walk = { seen: new Set<object>(), nested: fields ? null : undefined }
  return plain(value, 0, walk) && !fields?.some(key => key in Object.prototype)
    ? JSON.stringify(value, fields) : undefined
}

const { stringify } = JSON

/** Only inert JSON values can share a single synchronous privacy packet. */
export function observationTree(value: unknown): boolean {
  return value !== undefined && plain(value, 0, { seen: new Set(), json: true, dictionaries: true })
}

export function observationPacket(value: unknown): string | undefined {
  if (stringify !== JSON.stringify) return
  return plain(value, 0, { seen: new Set(), json: true }) ? stringify(value) : undefined
}

// Read a consecutive group of descriptors in the order requested by Rust.
export function readDataFields(value: object, keys?: string[]) {
  if (!readable(value)) return
  if (keys === undefined) return Object.getPrototypeOf(value) === Object.prototype && !Reflect.ownKeys(value).length
  const entries: unknown[] = []
  for (const key of keys) {
    const descriptor = Object.getOwnPropertyDescriptor(value, key)
    if (!descriptor) continue
    if (!('value' in descriptor)) return
    if (descriptor.value !== undefined) entries.push(key, descriptor.value)
  }
  return entries
}

type Packet = [Record<string, unknown>, boolean, [string, number, string][]?]

/** Reattach borrowed fields by input index, or freeze a detached result. */
export function materialize(packet: string | Packet, inputs: readonly unknown[] = [], errors?: object): object {
  const data = typeof packet === 'string' ? JSON.parse(packet) as Packet | { raise: string; args: unknown[] } : packet
  if (!Array.isArray(data)) throw Reflect.construct(Reflect.get(errors ?? globalThis, data.raise), data.args)
  const [result, frozen, references] = data
  if (references) for (const [target, index, key] of references)
    result[target] = Reflect.get(inputs[index] as object, key)
  return frozen ? deepFreeze(result) : result
}

function descriptor(source: object | null, key: string): PropertyDescriptor | undefined {
  for (let owner = source; owner !== null; owner = Object.getPrototypeOf(owner) as object | null) {
    const field = Object.getOwnPropertyDescriptor(owner, key)
    if (field) return field
  }
  return undefined
}

export function forward(receiver: object, method: (...args: unknown[]) => unknown) {
  return (...args: unknown[]) => Reflect.apply(method, receiver, args)
}

// A detached packet of dictionaries uses null prototypes at every object
// level. The reviver freezes children before their parents, including arrays.
const dictionaries = Object.freeze({
  snapshotPlain,
  materialize(packet: string): object {
    const [value] = JSON.parse(packet, (_, child: unknown) => {
      if (child === null || typeof child !== 'object') return child
      if (!Array.isArray(child)) Object.setPrototypeOf(child, null)
      return Object.freeze(child)
    }) as Packet
    return value
  },
})

export const plainData = Object.freeze({ hostBatch, snapshotPlain, materialize, dictionaries, descriptor, forward })
