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

/** Detach a value while preserving identity edges and host-only types. */
export function detachedFrozen<T>(value: T): T {
  return requireRustRuntime().coreJsGlue('detachedSnapshot', [
    value, detached, deepFreeze, (item: unknown) => typeof item,
  ]) as T
}
