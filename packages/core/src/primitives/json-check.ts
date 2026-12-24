import { requireRustRuntime } from '../internal/rust-runtime/index.ts'
import type { JsonValue } from './json.ts'
import { descriptor } from './graph-flags.ts'

// Captured at load. The pass keeps its state in linked entries, so code that
// changes a built-in prototype later can't alter the facts.
const { getOwnPropertyDescriptor, getPrototypeOf, prototype } = Object
const { isSafeInteger } = Number
const { isArray } = Array
const { apply, ownKeys } = Reflect
const IdentitySet = Set
const { add, delete: remove, has } = Set.prototype

/** The fact of a value that JSON can't hold as it is. */
export function scalarFacts(value: unknown): number {
  switch (typeof value) {
    case 'number': return value - value === 0 ? 0 : descriptor.nonFinite
    case 'undefined': return descriptor.undefined
    case 'bigint': return descriptor.bigint
    case 'function': return descriptor.function
    case 'symbol': return descriptor.symbol
    default: return 0
  }
}

interface Entry {
  readonly owner: object
  next: Entry | undefined
  outer: Entry | undefined
}

/**
 * Collect the descriptor facts of a graph without running a getter. One pass
 * in JS, because each property would cost a crossing. Rust supplies `stops`,
 * the facts that end the pass, and decides on the result. A repeated sibling
 * is read again.
 */
class Pass {
  found = 0
  private depth = 0
  /** The owners to read, the current path and the last child added. */
  private pending: Entry | undefined
  private path: Entry | undefined
  private last: Entry | undefined
  /** A long path changes from a scan to indexed identity checks. */
  private active: Set<object> | undefined

  constructor(private readonly stops: number, private readonly hostPrototype?: object) {}

  run(source: unknown): number {
    if (this.visit(source)) return this.found
    for (let entry = this.pending; entry; entry = this.pending) {
      if (entry === this.path) this.leave(entry)
      else {
        this.enter(entry)
        if (isArray(entry.owner) ? this.items(entry.owner) : this.fields(entry.owner)) break
      }
    }
    return this.found
  }

  /** Add a fact. The answer is true when the pass ends. */
  private ends(flag: number): boolean {
    this.found |= flag
    return (flag & this.stops) !== 0
  }

  private within(child: object): boolean {
    if (this.active) return apply(has, this.active, [child])
    for (let entry = this.path; entry; entry = entry.outer) if (entry.owner === child) return true
    return false
  }

  private visit(child: unknown): boolean {
    if (typeof child !== 'object' || child === null) return this.ends(scalarFacts(child))
    if (this.within(child)) return this.ends(descriptor.ancestor)
    // The first sibling leaves first. A proxy can observe the order.
    const { last } = this
    const entry: Entry = { owner: child, next: last ? last.next : this.pending, outer: undefined }
    if (last) last.next = entry
    else this.pending = entry
    this.last = entry
    return false
  }

  private slot(field: PropertyDescriptor | undefined, array: boolean): boolean {
    if (!field) return this.ends(descriptor.missing)
    if (!array && !field.enumerable && this.ends(descriptor.hidden)) return true
    return 'value' in field ? this.visit(field.value) : this.ends(descriptor.accessor)
  }

  private items(owner: object): boolean {
    const keys = ownKeys(owner).length
    const count = getOwnPropertyDescriptor(owner, 'length')?.value as number
    if (!isSafeInteger(count) || count < 0) return this.ends(descriptor.nonIndexLength)
    if (keys !== count + 1 && this.ends(descriptor.extraKeys)) return true
    for (let index = 0; index < count; index++) {
      if (this.slot(getOwnPropertyDescriptor(owner, index), true)) return true
    }
    return false
  }

  private fields(owner: object): boolean {
    const parent: unknown = getPrototypeOf(owner)
    const plain = parent === prototype || parent === null || parent === this.hostPrototype
    if (!plain && this.ends(descriptor.exotic)) return true
    const keys = ownKeys(owner)
    for (let index = 0; index < keys.length; index++) {
      const key = keys[index]!
      if (typeof key === 'symbol' && this.ends(descriptor.symbolKey)) return true
      if (this.slot(getOwnPropertyDescriptor(owner, key), false)) return true
    }
    return false
  }

  private enter(entry: Entry) {
    entry.outer = this.path
    this.path = entry
    this.last = undefined
    if (this.active) apply(add, this.active, [entry.owner])
    else if (++this.depth === 32) {
      this.active = new IdentitySet()
      for (let outer: Entry | undefined = entry; outer; outer = outer.outer) apply(add, this.active, [outer.owner])
    }
  }

  private leave(entry: Entry) {
    if (this.active) apply(remove, this.active, [entry.owner])
    else this.depth--
    this.path = entry.outer
    this.pending = entry.next
  }
}

function facts(source: unknown, stops: number, hostPrototype?: object): number {
  return new Pass(stops, hostPrototype).run(source)
}

export const reflection = { facts }

export function isLosslessHistoryClone(value: unknown, clone: typeof structuredClone | undefined): boolean {
  if (clone === undefined) return false
  return requireRustRuntime().coreJsGlue('descriptorGraph', [value, reflection, 'clone', clone]) as boolean
}

export function isLosslessJsonValue(value: unknown): value is JsonValue {
  return requireRustRuntime().coreJsGlue('descriptorGraph', [value, reflection, 'validate']) as boolean
}

export function jsonDescriptorFacts(value: unknown, hostPrototype?: object): number {
  return requireRustRuntime().coreJsGlue('descriptorGraph', [value, reflection, 'facts', hostPrototype]) as number
}
