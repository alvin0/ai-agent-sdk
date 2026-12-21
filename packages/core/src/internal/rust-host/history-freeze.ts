import { isProxy } from './plain.ts'
import { freezePacket } from './freeze-packet.ts'
import type { HistorySurfaceNode } from '../../agent/history/project.ts'
import type { HistoryEntry } from '../../agent/history/types.ts'
import { descriptor, scalarFacts } from '../../primitives/graph-flags.ts'

/** Only for an intrinsic structured clone after successful JSON encoding.
 * Data properties are enumerable and cycles have already been ruled out.
 * Keep the object references for freezing once Rust accepts the snapshot. */
export function captureGraph(root: object) {
  const objects = [root]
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
  return { objects, facts, arrays }
}

export function freezeClonedGraph<T extends object>(value: T): T {
  return freezePacket(value, true)
}

// On ordinary objects Object.keys already identified own enumerable fields.
// Check for a getter without allocating a descriptor for every data field.
// Hosts without the Annex B intrinsic stay on the structured clone path.
const lookupGetter = Object.getOwnPropertyDescriptor(Object.prototype, '__lookupGetter__')?.value as ((this: object, key: string) => unknown) | undefined

/** Copy plain data and collect graph facts together. Never invoke getters
 * speculatively. The intrinsic clone owns accessors, proxies, exotic values
 * and platforms without a proxy detector. Track aliases within one entry. */
export function capturePlain(source: HistoryEntry) {
  const { seq, event, surfaceOp } = source
  if (!isProxy || typeof lookupGetter !== 'function' || typeof surfaceOp !== 'string' || !event || typeof event !== 'object' ||
      isProxy(event) || Object.getPrototypeOf(event) !== Object.prototype) return
  const row: HistoryEntry = { seq, event: {} as HistoryEntry['event'], surfaceOp }
  const originals: object[] = [event]
  const objects: object[] = [row.event]
  // The two worklists already associate each original with its clone.
  // Scan a bounded prefix and index only the overflow of larger graphs.
  let overflow: Map<object, object> | undefined
  let facts = 0, arrays = 0
  for (let i = 0; i < originals.length; i++) {
    const item = originals[i]!
    const copy = objects[i]! as Record<string, unknown>
    const keys = Object.keys(item)
    const array = Array.isArray(item)
    if (array && keys.length !== item.length) return
    for (let j = 0; j < keys.length; j++) {
      const key = keys[j]!
      if ((array && key !== String(j)) || key in copy) return
      if (lookupGetter.call(item, key)) return
      const value = (item as Record<string, unknown>)[key]
      if (typeof value === 'object' && value !== null) {
        let child = overflow?.get(value)
        for (let k = 0; !child && k < originals.length && k < 16; k++) {
          if (originals[k] === value) child = objects[k]
        }
        if (!child) {
          if (isProxy(value)) return
          const list = Array.isArray(value)
          if (Object.getPrototypeOf(value) !== (list ? Array.prototype : Object.prototype)) return
          child = list ? [] : {}
          if (list) arrays++
          if (originals.length >= 16) (overflow ??= new Map()).set(value, child)
          originals.push(value)
          objects.push(child)
        }
        copy[key] = child
      } else {
        if (typeof value === 'function' || typeof value === 'symbol') return
        facts |= scalarFacts(value)
        copy[key] = value
      }
    }
  }
  objects.push(row)
  return { row, objects, facts, arrays }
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

/** The detached host already owns each admitted message. Publish its
 * immutable wrapper alongside it, without projecting or selecting rows. */
export class FrozenEntries {
  readonly rows: HistoryEntry[] = []
  private cached: readonly HistoryEntry[] | undefined
  readonly nodes: HistorySurfaceNode[] = []

  publish(row: HistoryEntry, objects: object[]) {
    this.cached = undefined
    this.rows.push(row)
    for (const object of objects) Object.freeze(object)
    if (Object.hasOwn(row.event, 'message') && 'message' in row.event) {
      this.nodes.push(Object.freeze({ seq: row.seq, message: row.event.message }))
    }
    return row
  }

  clear() {
    this.nodes.length = 0
    this.rows.length = 0
    this.cached = undefined
  }

  snapshot() {
    if (this.cached) return this.cached
    const entries = Object.freeze([...this.rows])
    if (Object.freeze !== freeze) return entries
    this.cached = entries
    if (typeof WeakRef === 'function') published.set(entries, new WeakRef(this.nodes))
    return entries
  }
}
