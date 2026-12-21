import { requireObservationRuntime } from '../../internal/rust-host/observation.ts'
import type { SpanId } from '../../observation/index.ts'

interface TraceProjectionIndex {
  open(id: SpanId, parent: SpanId | null): number
  latest(id: SpanId): number
  free?(): void
}

export function createTraceIndex(): TraceProjectionIndex {
  const runtime = requireObservationRuntime()
  const index = new runtime.TraceIndex()
  let released = false
  function assertLive() {
    if (released) throw runtime.coreJsGlue('traceIndexReleased', [])
  }
  const handles = new Map<unknown, number>()
  return {
    open(id, parent) {
      assertLive()
      let handle = handles.get(id)
      if (handle === undefined) {
        handle = handles.size
        handles.set(id, handle)
      }
      return index.open(handle, handles.get(parent), parent === null)
    },
    latest(id) { assertLive(); return index.latest(handles.get(id)) },
    free() {
      if (released) return
      released = true
      handles.clear()
      index.free?.()
    },
  }
}
