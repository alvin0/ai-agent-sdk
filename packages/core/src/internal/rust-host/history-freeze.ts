import { isProxy } from './plain.ts'
import { freezePacket } from './freeze-packet.ts'
import type { HistorySurfaceNode } from '../../agent/history/project.ts'
import type { HistoryEntry, SurfaceOp } from '../../agent/history/types.ts'
import { descriptor } from '../../primitives/graph-flags.ts'
import { scalarFacts } from '../../primitives/json-check.ts'
import { serializedHistory } from '../../agent/history/config.ts'

/** The copy of one row, its JSON and what Rust needs to admit it. */
interface Captured { row: HistoryEntry; packet: string; objects: object[]; facts: number; arrays: number }

/** Only for an intrinsic structured clone after successful JSON encoding.
 * Data properties are enumerable and cycles have already been ruled out.
 * Keep the object references for freezing once Rust accepts the snapshot. */
function captureGraph(root: HistoryEntry, packet: string): Captured {
  const objects: object[] = [root]
  let facts = 0, arrays = 0
  for (let i = 0; i < objects.length; i++) {
    const item = objects[i]!
    const values = Object.values(item)
    if (Array.isArray(item)) {
      arrays++
      if (values.length !== item.length) facts |= descriptor.extraKeys
    } else if (Object.getPrototypeOf(item) !== Object.prototype) facts |= descriptor.exotic
    for (const value of values) {
      if (typeof value === 'object' && value !== null) objects.push(value)
      else facts |= scalarFacts(value)
    }
  }
  return { row: root, packet, objects, facts, arrays }
}

export function freezeClonedGraph<T extends object>(value: T): T {
  return freezePacket(value, true)
}

// On ordinary objects Object.keys already identified own enumerable fields.
// Check for a getter without allocating a descriptor for every data field.
// Hosts without the Annex B intrinsic stay on the structured clone path.
const lookupGetter = Object.getOwnPropertyDescriptor(Object.prototype, '__lookupGetter__')?.value as (
  (this: object, key: string) => unknown) | undefined

// The two worklists already associate each original with its clone.
// Scan a bounded prefix and index only the overflow of larger graphs.
const scanned = 16
interface Copy { originals: object[]; objects: object[]; overflow?: Map<object, object>; facts: number; arrays: number }
const refused = Symbol()

function knownCopy(value: object, { originals, objects, overflow }: Copy): object | undefined {
  const known = overflow?.get(value)
  if (known) return known
  for (let i = 0; i < originals.length && i < scanned; i++) if (originals[i] === value) return objects[i]
  return undefined
}

function openCopy(value: object, copy: Copy): object | typeof refused {
  if (isProxy!(value)) return refused
  const list = Array.isArray(value)
  if (Object.getPrototypeOf(value) !== (list ? Array.prototype : Object.prototype)) return refused
  const child: object = list ? [] : {}
  if (list) copy.arrays++
  if (copy.originals.length >= scanned) (copy.overflow ??= new Map()).set(value, child)
  copy.originals.push(value)
  copy.objects.push(child)
  return child
}

function copyValue(value: unknown, copy: Copy): unknown {
  if (typeof value === 'object' && value !== null) return knownCopy(value, copy) ?? openCopy(value, copy)
  if (typeof value === 'function' || typeof value === 'symbol') return refused
  copy.facts |= scalarFacts(value)
  return value
}

function copyFields(source: object, target: Record<string, unknown>, copy: Copy): boolean {
  const keys = Object.keys(source)
  const array = Array.isArray(source)
  if (array && keys.length !== source.length) return false
  for (let index = 0; index < keys.length; index++) {
    const key = keys[index]!
    if ((array && key !== String(index)) || key in target || lookupGetter!.call(source, key)) return false
    const value = copyValue((source as Record<string, unknown>)[key], copy)
    if (value === refused) return false
    target[key] = value
  }
  return true
}

function plainEvent(event: unknown): event is object {
  return !!event && typeof event === 'object' && !isProxy!(event) && Object.getPrototypeOf(event) === Object.prototype
}

/** Copy plain data and collect graph facts together. Never invoke getters
 * speculatively. The intrinsic clone owns accessors, proxies, exotic values
 * and platforms without a proxy detector. Track aliases within one entry. */
function capturePlain(seq: number, event: unknown, surfaceOp: SurfaceOp): Captured | undefined {
  if (!isProxy || typeof lookupGetter !== 'function' || typeof surfaceOp !== 'string' || !plainEvent(event)) return
  const row: HistoryEntry = { seq, event: {} as HistoryEntry['event'], surfaceOp }
  const copy: Copy = { originals: [event], objects: [row.event], facts: 0, arrays: 0 }
  const { originals, objects } = copy
  for (let i = 0; i < originals.length; i++) {
    if (!copyFields(originals[i]!, objects[i] as Record<string, unknown>, copy)) return
  }
  objects.push(row)
  return { row, packet: serializedHistory(row), objects, facts: copy.facts, arrays: copy.arrays }
}

// A cached node is only a frozen pair of public field values. Every replay
// still captures the input and uses Rust's current ordering. Neither an old
// prefix nor a mutable external array should keep retired messages alive.
type Nodes = readonly HistorySurfaceNode[]
const published = new WeakMap<readonly HistoryEntry[], WeakRef<Nodes> | null>()
const freeze = Object.freeze

export function previousNodes(entries: readonly HistoryEntry[]) {
  return Object.freeze === freeze ? published.get(entries)?.deref() : undefined
}

export function rememberNodes(entries: readonly HistoryEntry[], nodes: Nodes) {
  // WeakRef keeps its referent alive until the job ends. Avoid pinning
  // one-off replay outputs when many prefixes are read synchronously.
  if (typeof WeakRef !== 'function' || Object.freeze !== freeze) return
  published.set(entries, published.has(entries) ? new WeakRef(nodes) : null)
}

// Each call visits every object of one row. Keep these loops in JS: an
// 8,192-block message would otherwise cross into Rust for every property.
export const graphHooks = { capturePlain, captureGraph, freeze,
  admitRow: (journal: { captureReceipt(packet: string, facts: number, arrays: number): string | undefined },
    { packet, facts, arrays }: Captured) => journal.captureReceipt(packet, facts, arrays),
  publishRow(state: { rows: HistoryEntry[]; cached: unknown }, { row, objects }: Captured) {
    state.cached = undefined
    state.rows.push(row)
    for (const object of objects) Object.freeze(object)
    return row
  },
  snapshot: (rows: HistoryEntry[]) => Object.freeze([...rows]),
}
