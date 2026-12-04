/**
 * In-place deep freeze used to publish immutable messages and configs.
 *
 * @module ai-agent-sdk/core/primitives/freeze
 */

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
  const seen = new WeakSet<object>()
  const pending: FreezeFrame[] = []
  visit(value, pending, seen)
  while (pending.length > 0) {
    const frame = pending[pending.length - 1]!
    const key = frame.keys[frame.next++]
    if (frame.next === frame.keys.length) pending.pop()
    if (key !== undefined) visit(frame.source[key], pending, seen)
  }
  return value
}

type FreezeFrame = { source: Record<string, unknown>; keys: string[]; next: number }

function visit(value: unknown, pending: FreezeFrame[], seen: WeakSet<object>): void {
  if (value === null || typeof value !== 'object' || value instanceof AbortSignal || seen.has(value)) return
  seen.add(value)
  Object.freeze(value)
  const keys = Object.keys(value)
  if (keys.length > 0) pending.push({ source: value as Record<string, unknown>, keys, next: 0 })
}
