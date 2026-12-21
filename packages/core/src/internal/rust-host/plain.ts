import { hostBatch } from './host-batch.ts'
import { deepFreeze } from '../../primitives/freeze.ts'

/** A lossless JSON snapshot for plain acyclic input. Undefined array slots
 * encode as null. Actual null in an array, holes and undefined object fields
 * take the live path. Never inspect an object without a proxy detector. */
type Builtins = { process?: { getBuiltinModule?(name: string): { types?: { isProxy(value: unknown): boolean } } } }
function proxyDetector() {
  // Some Edge runtimes expose a process shim that throws on Node API access.
  if ('EdgeRuntime' in globalThis) return undefined
  try { return (globalThis as Builtins).process?.getBuiltinModule?.('util')?.types?.isProxy }
  catch { return undefined }
}
export const isProxy = proxyDetector()

// A flat record can contain null or undefined scalar slots and one declared
// subrecord. JSON snapshots require a stricter, lossless representation.
function plain(value: unknown, depth: number, seen: Set<object>, nested?: string | null): boolean {
  if (nested !== undefined && value == null) return true
  if (typeof value === 'number') return Number.isFinite(value) && !Object.is(value, -0)
  if (typeof value !== 'object') return typeof value === 'string' || typeof value === 'boolean'
  if (!value || !isProxy || isProxy(value) || seen.has(value) || depth > 32) return false
  seen.add(value)
  const array = Array.isArray(value)
  if (array && nested !== undefined) return false
  const proto: unknown = Object.getPrototypeOf(value)
  if (proto !== (array ? Array.prototype : Object.prototype) && !(nested !== undefined && proto === null)) return false
  if ('toJSON' in value) return false
  const keys = Reflect.ownKeys(value)
  if (array && keys.length !== value.length + 1) return false
  for (let i = 0; i < keys.length; i++) {
    const key = keys[i]!
    if (array && key === 'length') continue
    if (typeof key !== 'string' || (array && key !== String(i))) return false
    const field = Object.getOwnPropertyDescriptor(value, key)
    if (!field?.enumerable || !('value' in field)) return false
    const item: unknown = field.value
    if (nested !== undefined && item !== null && typeof item === 'object' && (depth || key !== nested)) return false
    if (!(array && item === undefined) && !plain(item, depth + 1, seen, nested)) return false
  }
  return true
}

export function flatRecord(value: object, nested: string): boolean {
  return plain(value, 0, new Set(), nested)
}

// A named projection permits nullable scalars and omitted undefined fields.
// Fall back if a missing field might instead be supplied by the prototype.
export function snapshotPlain(value: unknown, fields?: string[]): string | undefined {
  return plain(value, 0, new Set(), fields ? null : undefined) && !fields?.some(key => key in Object.prototype)
    ? JSON.stringify(value, fields) : undefined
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
