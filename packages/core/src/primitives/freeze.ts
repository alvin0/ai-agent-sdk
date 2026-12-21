/**
 * In-place deep freeze used to publish immutable messages and configs.
 *
 * @module ai-agent-sdk/core/primitives/freeze
 */

import { requireRustRuntime } from '../internal/rust-runtime/index.ts'
/**
 * Deep-freeze a value in place with an ITERATIVE traversal, guarding cycles.
 *
 * Iterative rather than recursive so that a deeply nested message (a long tool
 * result chain, say) cannot blow the JavaScript call stack. {@link AbortSignal}
 * is skipped deliberately: it is the request's live cancellation channel and
 * freezing it breaks abort.
 * @param value - the value to freeze in place.
 * @returns the same value, frozen.
 */
export function deepFreeze<T>(value: T): T {
  return requireRustRuntime().coreJsGlue('freezeGraph', [value]) as T
}
