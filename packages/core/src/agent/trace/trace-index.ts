import { getRustRuntime } from '../../internal/rust-runtime/index.ts'
import type { SpanId } from '../../observation/index.ts'
import { utf16Units } from '../../primitives/utf16.ts'

interface TraceProjectionIndex {
  open(id: SpanId, parent: SpanId | null): number
  latest(id: SpanId): number
  free?(): void
}

const ROOT = new Uint16Array(0)
const MAX_DIRECT_ID_LENGTH = 128

export function createTraceIndex(): TraceProjectionIndex {
  const Rust = getRustRuntime()?.TraceIndex
  if (Rust === undefined) return new CompatibilityTraceIndex()
  const index = new Rust()
  const openText = index.openText?.bind(index)
  const latestText = index.latestText?.bind(index)
  let opaqueIds: Map<unknown, string> | undefined
  function key(id: unknown, create: boolean): string {
    // Preserve host identity for untyped values and avoid copying unbounded
    // IDs across the binding. The encoded key space is disjoint from direct strings.
    if (typeof id === 'string' && id.length <= MAX_DIRECT_ID_LENGTH) {
      if (id.length === 0) return '\0'
      return id[0] === '\0' ? '\0' + id : id
    }
    const existing = opaqueIds?.get(id)
    if (existing !== undefined) return existing
    if (!create) return ''
    opaqueIds ??= new Map()
    const next = '\0#' + opaqueIds.size
    opaqueIds.set(id, next)
    return next
  }
  return {
    open(id, parent) {
      const span = key(id, true)
      const parentKey = parent === null ? null : key(parent, false)
      return openText === undefined
        ? index.open(utf16Units(span), parentKey === null ? ROOT : utf16Units(parentKey))
        : openText(span, parentKey)
    },
    latest(id) {
      const span = key(id, false)
      return latestText === undefined ? index.latest(utf16Units(span)) : latestText(span)
    },
    free() { index.free?.() },
  }
}

class CompatibilityTraceIndex implements TraceProjectionIndex {
  private readonly starts = new Map<SpanId, number>()
  private opened = 0

  open(id: SpanId, parent: SpanId | null): number {
    this.starts.set(id, ++this.opened)
    return parent === null ? 0 : this.latest(parent)
  }

  latest(id: SpanId): number {
    return this.starts.get(id) ?? 0
  }
}
