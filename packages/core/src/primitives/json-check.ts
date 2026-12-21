import { requireRustRuntime } from '../internal/rust-runtime/index.ts'
import type { JsonValue } from './json.ts'
import { descriptor, scalarFacts } from './graph-flags.ts'

const { getOwnPropertyDescriptor, getPrototypeOf } = Object
const { ownKeys } = Reflect

// Read own descriptors, never property values through a getter. The identity
// set tracks only the current path. A later alias must be probed independently.
function reflectGraph(source: object, hostPrototype?: object): number {
  let facts = 0
  // Most property graphs have short paths. Keep the current path on a
  // stack and switch to indexed identity checks for deep graphs.
  const ancestors: object[] = []
  let active: Set<object> | undefined
  const pending: object[] = [source]
  while (pending.length) {
    const value = pending.pop()!
    if (ancestors.length && ancestors[ancestors.length - 1] === value) {
      ancestors.pop()
      active?.delete(value)
      continue
    }
    ancestors.push(value)
    if (active) active.add(value)
    else if (ancestors.length === 32) active = new Set(ancestors)
    pending.push(value)
    const array = Array.isArray(value)
    if (!array) {
      const prototype: unknown = getPrototypeOf(value)
      if (prototype !== Object.prototype && prototype !== null && prototype !== hostPrototype) return facts | descriptor.exotic
    }
    const keys = ownKeys(value)
    let length = keys.length
    if (array) {
      const count: unknown = getOwnPropertyDescriptor(value, 'length')?.value
      if (typeof count !== 'number' || !Number.isSafeInteger(count) || count < 0) return facts | descriptor.nonIndexLength
      if (length !== count + 1) return facts | descriptor.extraKeys
      length = count
    }
    const start = pending.length
    for (let index = 0; index < length; index++) {
      const key = array ? String(index) : keys[index]!
      if (typeof key !== 'string') return facts | descriptor.symbolKey
      const field = getOwnPropertyDescriptor(value, key)
      if (!field) return facts | descriptor.missing
      if (!array && !field.enumerable) return facts | descriptor.hidden
      if (!('value' in field)) return facts | descriptor.accessor
      const child: unknown = field.value
      if (typeof child === 'object' && child !== null) {
        if (active ? active.has(child) : ancestors.includes(child)) return facts | descriptor.ancestor
        pending.push(child)
      } else {
        facts |= scalarFacts(child)
      }
    }
    // Preserve the observable order of proxy traps across siblings.
    for (let left = start, right = pending.length - 1; left < right; left++, right--) {
      const previous = pending[left]!
      pending[left] = pending[right]!
      pending[right] = previous
    }
  }
  return facts
}

/** Next Edge can allocate structured clones in a separate realm. Only the
 * journal, which owns the clone function and detached values, uses this path. */
export function isLosslessHistoryClone(value: unknown, clone: typeof structuredClone | undefined): boolean {
  if (clone === undefined || clone !== globalThis.structuredClone) return false
  try {
    const prototype: unknown = Object.getPrototypeOf(clone({}))
    if (prototype === null || prototype === Object.prototype || typeof prototype !== 'object'
      || Object.getPrototypeOf(prototype) !== null) return false
    return validate(value, prototype)
  } catch { return false }
}

export function isLosslessJsonValue(value: unknown): value is JsonValue {
  return validate(value)
}

function validate(value: unknown, hostPrototype?: object): boolean {
  const runtime = requireRustRuntime()
  return runtime.jsonGraph(0, jsonDescriptorFacts(value, hostPrototype), 0) === 1
}

export function jsonDescriptorFacts(value: unknown, hostPrototype?: object): number {
  try {
    return typeof value === 'object' && value !== null ? reflectGraph(value, hostPrototype) : scalarFacts(value)
  } catch {
    return descriptor.missing
  }
}
