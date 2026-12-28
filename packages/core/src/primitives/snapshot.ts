/** Detach and recursively freeze a value before crossing an observer boundary. */

import { requireRustRuntime } from '../internal/rust-runtime/index.ts'
import { deepFreeze } from './freeze.ts'

/**
 * Plain-data snapshots this module produced. Each is detached from live state and
 * deeply frozen, so handing it out again — or embedding it in a new snapshot — is
 * indistinguishable from copying it, minus the copy. Structured-clone results are
 * never listed: freezing does not make a Date, Map or Set immutable, so each call
 * must still hand out its own copy of those.
 */
const detached = new WeakSet<object>()

/** Whether a value is one of this module's detached plain-data snapshots. */
export function isDetachedPlainSnapshot(value: object): boolean {
  return detached.has(value)
}

/** Freeze a freshly built plain-data copy and record it as a detached snapshot. */
export function sealDetachedPlainSnapshot<T extends object>(copy: T): T {
  Object.freeze(copy)
  detached.add(copy)
  return copy
}

function objectToCopy(node: unknown): node is object {
  return node !== null && typeof node === "object" && !detached.has(node)
}

const cloneRequired = Symbol()
let depth: number | undefined

/** Copy the live graph in one pass. Only completed copies acquire the detached brand. */
export function detachedFrozen<T>(value: T): T {
  const limit = depth ??= requireRustRuntime().jsonGraph(2, 0, 0)
  const copies = new Map<object, object>()
  function visit(node: unknown, level: number): unknown {
    if (typeof node === "symbol" || typeof node === "function") throw cloneRequired
    if (!objectToCopy(node)) return node
    const prior = copies.get(node)
    if (prior) return prior
    if (level > limit) throw cloneRequired
    const proto: unknown = Object.getPrototypeOf(node)
    if (Array.isArray(node)) return array(node, proto, level)
    if (proto !== null && proto !== Object.prototype) throw cloneRequired
    return record(node, level)
  }
  function record(node: object, level: number) {
    const copy = {}
    copies.set(node, copy)
    for (const key of Object.keys(node)) {
      const item = visit(Reflect.get(node, key), level + 1)
      if (key === "__proto__") {
        Object.defineProperty(copy, key, { value: item, writable: true, enumerable: true, configurable: true })
      } else Reflect.set(copy, key, item)
    }
    return copy
  }
  function array(node: unknown[], proto: unknown, level: number) {
    if (proto !== Array.prototype || Object.keys(node).length !== node.length) throw cloneRequired
    const copy = new Array<unknown>(node.length)
    copies.set(node, copy)
    for (let i = 0; i < node.length; i++) copy[i] = visit(node[i], level + 1)
    return copy
  }
  try {
    const output = visit(value, 1)
    for (const copy of copies.values()) sealDetachedPlainSnapshot(copy)
    return output as T
  } catch (error) {
    if (error !== cloneRequired) throw error
    const clone = structuredClone(value)
    return value !== null && typeof value === "object" ? deepFreeze(clone) : clone
  }
}
