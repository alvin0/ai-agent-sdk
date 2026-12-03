import { getRustRuntime, type RustRuntime } from '../internal/rust-runtime/index.ts'
import type { BusOptions, QueueEntry } from './bus-types.ts'

const BATCH_WINDOW = 256

interface BatchSelection {
  readonly queue: Iterable<QueueEntry>
  readonly targetIds: ReadonlySet<string>
  readonly exporterId: string
  readonly limits: Pick<BusOptions, 'maxBatchEvents' | 'maxBatchBytes'>
}

export function selectObservationBatch(selection: BatchSelection): QueueEntry[] {
  const runtime = getRustRuntime()
  return runtime === undefined ? compatibilityBatch(selection) : rustBatch(runtime, selection)
}

function compatibilityBatch({ queue, targetIds, exporterId, limits }: BatchSelection): QueueEntry[] {
  const entries: QueueEntry[] = []
  let bytes = 0
  for (const entry of queue) {
    if (!targetIds.has(entry.event.eventId) || !entry.pending.has(exporterId)) continue
    if (entries.length >= limits.maxBatchEvents || bytes + entry.bytes > limits.maxBatchBytes) break
    entries.push(entry)
    bytes += entry.bytes
  }
  return entries
}

function rustBatch(runtime: RustRuntime, { queue, targetIds, exporterId, limits }: BatchSelection): QueueEntry[] {
  const { maxBatchBytes, maxBatchEvents } = limits
  const entries: QueueEntry[] = []
  let sizes = new Float64Array(Math.min(maxBatchEvents, BATCH_WINDOW))
  let offset = 0
  let bytes = 0
  for (const entry of queue) {
    if (!targetIds.has(entry.event.eventId) || !entry.pending.has(exporterId)) continue
    sizes[entries.length - offset] = entry.bytes
    entries.push(entry)
    if (entries.length - offset !== sizes.length) continue
    const result = runtime.standaloneDeliveryBatchPrefix(sizes, bytes, maxBatchBytes)
    if (result[0]! < sizes.length || entries.length === maxBatchEvents) {
      entries.length = offset + result[0]!
      return entries
    }
    offset = entries.length
    bytes = result[1]!
    // The last window may be narrower than the reusable buffer.
    if (maxBatchEvents - offset < sizes.length) sizes = new Float64Array(maxBatchEvents - offset)
  }
  if (entries.length !== offset) {
    const remaining = sizes.subarray(0, entries.length - offset)
    const result = runtime.standaloneDeliveryBatchPrefix(remaining, bytes, maxBatchBytes)
    entries.length = offset + result[0]!
  }
  return entries
}
